import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText
import primitives.OptionalCap

## SSH Viewer — RFC 4253 SSH-2.0 banner/KEXINIT, host-key store, ID_DISPLAY,
## and #5902 OSC 133 vs raw PTY capability separation.
##
## Features:
## - RFC 4253 `SSH-2.0-id-ssh-viewer` banner & `SSH_MSG_KEXINIT` (code 20)
##   handshake tracking.
## - Host-key verification store (`host -> SHA256:...`): matching fingerprint
##   verifies (`host_key_verified: true`); mismatch loudly rejected with
##   exact `host_key_mismatch`.
## - `ID_DISPLAY` mode management (`alternate`, `primary`, `text`; default `text`),
##   emitting `ERROR: unknown_display_mode` on invalid values.
## - `#5902` capability separation: default surface `osc133_command_blocks`
##   (`raw_pty_granted: false`, `instance_bound: true`). `exec <cmd>` outputs
##   a clean OSC 133 JSON command block with ZERO raw ESC bytes; `pty raw`
##   without an explicit grant refuses with `ERROR: raw_pty_capability_required`.
## - Arcade CHALLENGE mode (`challenge`): 6 escalating multiple-choice rounds
##   about SSH (port 22, host keys / known_hosts, key types, auth methods,
##   channels, agent-forwarding risk), 3 lives, streak scoring, hints at
##   -25 pts once per round (debt when broke, never free), win at >= 4/6.
##   The seed rotates question order and option order so replays differ
##   (variant 0 is the original order); hint debt survives restart /
##   challenge-off / next, so hints are never free. Every rejection is
##   a loud ERROR + DANGER notice, extra words are never ignored, and a
##   failed connect/pty attempt changes no session state. Additive only:
##   fresh idle seed-0 records/snapshots are byte-identical to the
##   viewer-only format; challenge state is stored only while a run is
##   active or carried debt/run-count remains.

HostKeyEntry : {
    host : Str,
    fingerprint : Str,
}

CommandBlock : {
    command : Str,
    exit_status : U64,
    raw_pty_granted : Bool,
}

ChallengeState : {
    is_active : Bool,
    is_over : Bool,
    is_won : Bool,
    round : U64,
    correct : U64,
    lives : U64,
    streak : U64,
    best_streak : U64,
    score : U64,
    banked : U64,
    level : U64,
    hints_used : U64,
    variant : U64,
    hint_round : U64,
    hint_debt : U64,
    runs : U64,
}

Model : {
    banner : Str,
    protocol_version : Str,
    kexinit_code : U64,
    kexinit_seen : Bool,
    handshake_state : Str,
    connected : Bool,
    host : Str,
    host_key_verified : Bool,
    known_hosts : List(HostKeyEntry),
    display_mode : Str,
    surface : Str,
    raw_pty_granted : Bool,
    instance_bound : Bool,
    command_blocks : List(CommandBlock),
    last_error : Str,
    last_msg : Str,
    steps : U64,
    seed : U64,
    challenge : ChallengeState,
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
    banner: "SSH-2.0-id-ssh-viewer",
    protocol_version: "2.0",
    kexinit_code: 20,
    kexinit_seen: Bool.False,
    handshake_state: "idle",
    connected: Bool.False,
    host: "",
    host_key_verified: Bool.False,
    known_hosts: [],
    display_mode: "text",
    surface: "osc133_command_blocks",
    raw_pty_granted: Bool.False,
    instance_bound: Bool.True,
    command_blocks: [],
    last_error: "",
    last_msg: "READY ssh-viewer banner=SSH-2.0-id-ssh-viewer display=text surface=osc133_command_blocks",
    steps: 0,
    seed: seed,
    challenge: challenge_idle,
}

challenge_idle : ChallengeState
challenge_idle = {
    is_active: Bool.False,
    is_over: Bool.False,
    is_won: Bool.False,
    round: 1,
    correct: 0,
    lives: 3,
    streak: 0,
    best_streak: 0,
    score: 0,
    banked: 0,
    level: 1,
    hints_used: 0,
    variant: 0,
    hint_round: 0,
    hint_debt: 0,
    runs: 0,
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

# --- Command Dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    match cmd.command {
        "" => reject(model, "empty_command", "ERROR: empty_command DANGER: nothing was entered -- type 'help' or start the game. ${challenge_buttons(model)}")
        "connect" => handle_connect(model, cmd)
        "pin" => handle_pin(model, cmd)
        "display" => handle_display(model, cmd)
        "exec" => handle_exec(model, cmd)
        "pty" => handle_pty(model, cmd)
        "challenge" => handle_challenge(model, cmd)
        "play" => handle_challenge(model, cmd)
        "start" => handle_challenge(model, cmd)
        "restart" => handle_restart(model, cmd)
        "answer" => handle_answer_cmd(model, cmd)
        "1" => handle_bare_answer(model, cmd, 1)
        "2" => handle_bare_answer(model, cmd, 2)
        "3" => handle_bare_answer(model, cmd, 3)
        "4" => handle_bare_answer(model, cmd, 4)
        "a" => handle_bare_answer(model, cmd, 1)
        "b" => handle_bare_answer(model, cmd, 2)
        "c" => handle_bare_answer(model, cmd, 3)
        "d" => handle_bare_answer(model, cmd, 4)
        "hint" => handle_hint(model, cmd)
        "next" => handle_next(model, cmd)
        "disconnect" => handle_disconnect(model, cmd)
        "status" => handle_status(model, cmd)
        "help" => handle_help(model, cmd)
        "quit" => handle_quit(model, cmd)
        _ => reject(model, "unknown_command", "ERROR: unknown_command ${cmd.command} DANGER: that command does nothing here -- type 'help'. ${challenge_buttons(model)}")
    }
}

# Every rejection is loud: an ERROR code, a DANGER explanation of what to do
# instead, and the declared Buttons row for the current state.
reject : Model, Str, Str -> Model
reject = |model, code, msg| {
    ..model,
    last_error: code,
    last_msg: msg,
    steps: model.steps + 1,
}

# Extra words are never silently ignored: a command that takes `allowed`
# positional args rejects surplus args and any key=value params.
has_extra : Line.Command, U64 -> Bool
has_extra = |cmd, allowed|
    List.len(cmd.args) > allowed or !List.is_empty(cmd.params)

reject_extra : Model, Str -> Model
reject_extra = |model, usage|
    reject(model, "extra_args", "ERROR: extra_args DANGER: extra words are not ignored -- use exactly '${usage}'. ${challenge_buttons(model)}")

handle_disconnect : Model, Line.Command -> Model
handle_disconnect = |model, cmd|
    if has_extra(cmd, 0) {
        reject_extra(model, "disconnect")
    } else if !model.connected {
        reject(model, "not_connected", "ERROR: not_connected DANGER: there is no SSH session to disconnect. ${challenge_buttons(model)}")
    } else {
        {
            ..model,
            connected: Bool.False,
            host_key_verified: Bool.False,
            kexinit_seen: Bool.False,
            handshake_state: "disconnected",
            raw_pty_granted: Bool.False,
            surface: "osc133_command_blocks",
            last_error: "",
            last_msg: "DISCONNECTED",
            steps: model.steps + 1,
        }
    }

handle_status : Model, Line.Command -> Model
handle_status = |model, cmd|
    if has_extra(cmd, 0) {
        reject_extra(model, "status")
    } else {
        ch_suffix = if model.challenge.is_active { " ${challenge_hud(model.challenge)}" } else { "" }
        {
            ..model,
            steps: model.steps + 1,
            last_error: "",
            last_msg: "STATUS banner=${model.banner} connected=${bool_str(model.connected)} host=${model.host} kexinit=${bool_str(model.kexinit_seen)} verified=${bool_str(model.host_key_verified)} display=${model.display_mode} surface=${model.surface} raw_pty=${bool_str(model.raw_pty_granted)}${ch_suffix}",
        }
    }

handle_help : Model, Line.Command -> Model
handle_help = |model, cmd|
    if has_extra(cmd, 0) {
        reject_extra(model, "help")
    } else {
        {
            ..model,
            steps: model.steps + 1,
            last_error: "",
            last_msg: "GOAL: win the SSH challenge with >= 4/6 correct before your lives run out. COMMANDS: connect <host> <fingerprint> [raw_pty=true|false] [grant_pty=true|false] | pin <host> <fingerprint> | display <alternate|primary|text> | exec <cmd> | pty raw | disconnect | challenge | answer <1-4> (or bare 1-4 / a-d) | hint (once per round, debt if broke) | next (harder run after game over) | restart | challenge off | quit. ${challenge_buttons(model)}",
        }
    }

handle_pin : Model, Line.Command -> Model
handle_pin = |model, cmd| {
    host = match Line.arg(cmd, 0) {
        Ok(h) => Line.format_line(h)
        Err(_) => ""
    }
    fp = match Line.arg(cmd, 1) {
        Ok(f) => Line.format_line(f)
        Err(_) => ""
    }
    if has_extra(cmd, 2) {
        reject_extra(model, "pin <host> <fingerprint>")
    } else if host == "" or fp == "" {
        {
            ..model,
            last_error: "invalid_pin_args",
            last_msg: "ERROR: invalid_pin_args",
            steps: model.steps + 1,
        }
    } else {
        next_hosts = upsert_host_key(model.known_hosts, host, fp)
        {
            ..model,
            known_hosts: next_hosts,
            last_error: "",
            last_msg: "PINNED ${host} ${fp}",
            steps: model.steps + 1,
        }
    }
}

handle_connect : Model, Line.Command -> Model
handle_connect = |model, cmd| {
    host = match Line.arg(cmd, 0) {
        Ok(h) => Line.format_line(h)
        Err(_) => ""
    }
    fp = match Line.arg(cmd, 1) {
        Ok(f) => Line.format_line(f)
        Err(_) => ""
    }
    if List.len(cmd.args) > 2 {
        reject_extra(model, "connect <host> <fingerprint> [raw_pty=true|false] [grant_pty=true|false]")
    } else if connect_params_bad(cmd) {
        reject(model, "invalid_connect_params", "ERROR: invalid_connect_params DANGER: only raw_pty=true|false and grant_pty=true|false are accepted, once each -- nothing was connected.")
    } else if host == "" or fp == "" {
        {
            ..model,
            last_error: "missing_connect_args",
            last_msg: "ERROR: missing_connect_args",
            steps: model.steps + 1,
        }
    } else if !Str.starts_with(fp, "SHA256:") {
        {
            ..model,
            last_error: "host_key_mismatch",
            last_msg: "ERROR: host_key_mismatch host=${host}",
            steps: model.steps + 1,
        }
    } else {
        key_check = match find_host_key(model.known_hosts, host) {
            Ok(expected_fp) =>
                if expected_fp == fp {
                    Ok(model.known_hosts)
                } else {
                    Err(HostKeyMismatch)
                }
            Err(_) => Ok(upsert_host_key(model.known_hosts, host, fp))
        }
        match key_check {
            Err(_) => {
                ..model,
                last_error: "host_key_mismatch",
                last_msg: "ERROR: host_key_mismatch host=${host}",
                steps: model.steps + 1,
            }
            Ok(updated_hosts) => {
                req_raw = parse_bool_param(cmd, "raw_pty", Bool.False)
                grant_raw = parse_bool_param(cmd, "grant_pty", Bool.False)
                if req_raw and !grant_raw {
                    {
                        ..model,
                        last_error: "raw_pty_capability_required",
                        last_msg: "ERROR: raw_pty_capability_required",
                        steps: model.steps + 1,
                    }
                } else {
                    eff_raw = req_raw and grant_raw
                    eff_surface = if eff_raw { "raw_pty" } else { "osc133_command_blocks" }
                    {
                        ..model,
                        connected: Bool.True,
                        host: host,
                        known_hosts: updated_hosts,
                        host_key_verified: Bool.True,
                        kexinit_seen: Bool.True,
                        handshake_state: "kexinit_exchanged",
                        surface: eff_surface,
                        raw_pty_granted: eff_raw,
                        instance_bound: Bool.True,
                        last_error: "",
                        last_msg: "CONNECTED ${host} banner=${model.banner} kexinit=20 host_key_verified=true surface=${eff_surface} raw_pty_granted=${bool_str(eff_raw)}",
                        steps: model.steps + 1,
                    }
                }
            }
        }
    }
}

handle_display : Model, Line.Command -> Model
handle_display = |model, cmd| {
    raw_mode = match Line.arg(cmd, 0) {
        Ok(m) => lowercase_ascii(Line.format_line(m))
        Err(_) => ""
    }
    if has_extra(cmd, 1) {
        reject_extra(model, "display <alternate|primary|text>")
    } else if raw_mode == "alternate" or raw_mode == "primary" or raw_mode == "text" {
        {
            ..model,
            display_mode: raw_mode,
            last_error: "",
            last_msg: "DISPLAY=${raw_mode}",
            steps: model.steps + 1,
        }
    } else {
        {
            ..model,
            last_error: "unknown_display_mode",
            last_msg: "ERROR: unknown_display_mode",
            steps: model.steps + 1,
        }
    }
}

handle_exec : Model, Line.Command -> Model
handle_exec = |model, cmd| {
    exec_cmd = Line.sanitize(RocText.split_first_word(cmd.raw).rest)
    if exec_cmd == "" {
        {
            ..model,
            last_error: "missing_command",
            last_msg: "ERROR: missing_command",
            steps: model.steps + 1,
        }
    } else {
        blk = {
            command: exec_cmd,
            exit_status: 0,
            raw_pty_granted: model.raw_pty_granted,
        }
        next_blocks = append_block_capped(model.command_blocks, blk, 16)
        json_line = format_osc133_block(blk)
        {
            ..model,
            command_blocks: next_blocks,
            last_error: "",
            last_msg: json_line,
            steps: model.steps + 1,
        }
    }
}

handle_pty : Model, Line.Command -> Model
handle_pty = |model, cmd| {
    sub = match Line.arg(cmd, 0) {
        Ok(a) => lowercase_ascii(Line.format_line(a))
        Err(_) => ""
    }
    if has_extra(cmd, 1) {
        reject_extra(model, "pty raw")
    } else if sub == "raw" {
        if model.raw_pty_granted {
            {
                ..model,
                surface: "raw_pty",
                last_error: "",
                last_msg: "PTY_RAW granted=true instance_bound=true",
                steps: model.steps + 1,
            }
        } else {
            {
                ..model,
                last_error: "raw_pty_capability_required",
                last_msg: "ERROR: raw_pty_capability_required",
                steps: model.steps + 1,
            }
        }
    } else {
        {
            ..model,
            last_error: "unknown_pty_subcommand",
            last_msg: "ERROR: unknown_pty_subcommand",
            steps: model.steps + 1,
        }
    }
}

# --- Arcade Challenge Mode -------------------------------------------------
#
# Rules (also in README): 6 multiple-choice rounds, 3 lives at level 1.
# A wrong answer costs 1 life, resets the streak, and advances to the next
# round (one try per round); running out of lives before round 6 ends the
# run in a loss. Finishing round 6 with >= 4 correct wins (even if the last
# answer spent the last life -- the goal was met). Correct answers score
# (100 + 25 * current streak) * level. `hint` costs 25 * level pts once
# per round (shortfall becomes capped hint debt, which survives restart/
# off/next) and does not advance the round. `next` is refused mid-game;
# after game over it banks the run score and starts a harder run (level + 1:
# fewer lives, pricier hints, multiplied points). `challenge off` or `quit`
# while a challenge is active exits back to the viewer; `quit` while idle
# keeps its original viewer behaviour.

challenge_lives_for_level : U64 -> U64
challenge_lives_for_level = |level|
    if level <= 1 { 3 } else if level == 2 { 2 } else { 1 }

challenge_hint_cost : ChallengeState -> U64
challenge_hint_cost = |ch| 25 * ch.level

# Hint debt is real debt: a hint taken while broke is repaid out of the
# next points earned, so hints are never free at score 0.
challenge_total : ChallengeState -> U64
challenge_total = |ch|
    if ch.banked + ch.score >= ch.hint_debt {
        ch.banked + ch.score - ch.hint_debt
    } else {
        0
    }

challenge_net : ChallengeState -> U64
challenge_net = |ch| if ch.score >= ch.hint_debt { ch.score - ch.hint_debt } else { 0 }

# The seed plus the count of runs started rotates the question order
# (and, via variant % 4, the option order, so a memorised answer
# sequence does not replay); `next`/`restart` rotate it again. Variant 0
# is the original fixed order, so legacy/seed-0 first runs and old
# snapshots play exactly as before. Deriving it from runs (not steps)
# means spamming help/junk cannot farm a chosen variant.
challenge_q : ChallengeState -> U64
challenge_q = |ch| ((ch.round - 1 + ch.variant) % 6) + 1

challenge_start_variant : Model -> U64
challenge_start_variant = |model| (model.seed + model.challenge.runs) % 6

challenge_grade : ChallengeState -> Str
challenge_grade = |ch|
    if !ch.is_over {
        ""
    } else if !ch.is_won {
        "F"
    } else if challenge_net(ch) >= 900 * ch.level {
        "S"
    } else if challenge_net(ch) >= 650 * ch.level {
        "A"
    } else if challenge_net(ch) >= 500 * ch.level {
        "B"
    } else if challenge_net(ch) >= 350 * ch.level {
        "C"
    } else {
        "D"
    }

challenge_hud : ChallengeState -> Str
challenge_hud = |ch| {
    danger = if ch.is_active and !ch.is_over and ch.lives == 1 {
        " DANGER: last life!"
    } else if ch.is_active and !ch.is_over and ch.correct + (7 - ch.round) < 4 {
        " DANGER: win out of reach -- playing for score!"
    } else {
        ""
    }
    debt = if ch.hint_debt > 0 { " hint_debt=${U64.to_str(ch.hint_debt)}" } else { "" }
    "CHALLENGE goal=win>=4/6 score=${U64.to_str(challenge_total(ch))} (run=${U64.to_str(ch.score)} banked=${U64.to_str(ch.banked)}${debt}) round=${U64.to_str(ch.round)}/6 correct=${U64.to_str(ch.correct)} lives=${U64.to_str(ch.lives)} streak=${U64.to_str(ch.streak)} level=${U64.to_str(ch.level)}${danger}"
}

challenge_banner : ChallengeState -> Str
challenge_banner = |ch| {
    tail = if ch.level >= 20 {
        "'challenge' restarts at level 1, 'challenge off' returns to the viewer"
    } else {
        "'next' banks the score into a harder run, 'challenge' restarts, 'challenge off' returns to the viewer"
    }
    if ch.is_won {
        "*** CHALLENGE WIN *** grade=${challenge_grade(ch)} correct=${U64.to_str(ch.correct)}/6 score=${U64.to_str(challenge_total(ch))} lives_left=${U64.to_str(ch.lives)} best_streak=${U64.to_str(ch.best_streak)} -- ${tail}"
    } else {
        "*** CHALLENGE LOSE *** grade=${challenge_grade(ch)} correct=${U64.to_str(ch.correct)}/6 score=${U64.to_str(challenge_total(ch))} lives_left=${U64.to_str(ch.lives)} best_streak=${U64.to_str(ch.best_streak)} -- ${tail}"
    }
}

# Declared verbatim Buttons row: every label is an exact command the
# parser accepts (case-insensitively), so the default-controls deck, the
# text box, and the Quake terminal all drive the same commands. No dead
# buttons: `next` only appears once the run is over and below level 20,
# `[hint]` only while this round's hint is unspent, `[disconnect]` only
# while connected; layout actions mirror this row verbatim.
challenge_buttons : Model -> Str
challenge_buttons = |model| {
    ch = model.challenge
    if !ch.is_active {
        if model.connected {
            "Buttons: [challenge] [help] [status] [exec ls -la] [display text] [disconnect]"
        } else {
            "Buttons: [challenge] [help] [status] [exec ls -la] [display text]"
        }
    } else if ch.is_over {
        if ch.level >= 20 {
            "Buttons: [challenge] [help] [challenge off]"
        } else {
            "Buttons: [next] [challenge] [help] [challenge off]"
        }
    } else if ch.hint_round == ch.round {
        # This round's hint is spent: no dead [hint] button.
        "Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [help] [challenge off]"
    } else {
        "Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [hint] [help] [challenge off]"
    }
}

challenge_panel_text : Model -> Str
challenge_panel_text = |model| {
    ch = model.challenge
    if !ch.is_active {
        danger = if ch.hint_debt > 0 {
            "DANGER: hint_debt=${U64.to_str(ch.hint_debt)} carried over -- hints are never free; earned points repay it first."
        } else {
            "DANGER: a wrong answer costs 1 life; hints cost 25 pts once per round (debt if broke, and debt survives restart)."
        }
        Line.format_lines([
            "GOAL: win the SSH arcade challenge with >= 4/6 correct before your 3 lives run out; streaks multiply points, hints cost 25 pts (debt if broke), 'next' after game over banks the score into a harder run.",
            danger,
            challenge_buttons(model),
        ])
    } else if ch.is_over {
        Line.format_lines([
            "GOAL: win>=4/6 -- bank the score with 'next' into a harder run, or restart fresh with 'challenge'.",
            challenge_hud(ch),
            challenge_banner(ch),
            challenge_buttons(model),
        ])
    } else {
        q = challenge_q(ch)
        offset = ch.variant % 4
        Line.format_lines([
            "GOAL: >= 4/6 correct wins; a wrong answer costs 1 life.",
            challenge_hud(ch),
            "Q${U64.to_str(ch.round)}/6: ${challenge_question(q)}",
            "1) ${challenge_option(q, ((0 + offset) % 4) + 1)}",
            "2) ${challenge_option(q, ((1 + offset) % 4) + 1)}",
            "3) ${challenge_option(q, ((2 + offset) % 4) + 1)}",
            "4) ${challenge_option(q, ((3 + offset) % 4) + 1)}",
            challenge_buttons(model),
        ])
    }
}

handle_challenge : Model, Line.Command -> Model
handle_challenge = |model, cmd| {
    sub = match Line.arg(cmd, 0) {
        Ok(a) => lowercase_ascii(Line.format_line(a))
        Err(_) => ""
    }
    if has_extra(cmd, 1) {
        reject_extra(model, "challenge")
    } else if sub == "off" or sub == "stop" {
        handle_challenge_off(model, "challenge off")
    } else if sub == "" or sub == "start" or sub == "on" {
        if model.challenge.is_active and !model.challenge.is_over {
            reject(model, "challenge_already_active", "ERROR: challenge_already_active DANGER: a run is already in progress -- finish it, 'restart' it, or 'challenge off'. ${challenge_hud(model.challenge)} ${challenge_buttons(model)}")
        } else {
            start_challenge(model, "CHALLENGE START")
        }
    } else {
        reject(model, "unknown_challenge_subcommand", "ERROR: unknown_challenge_subcommand ${sub} DANGER: use 'challenge' to start or 'challenge off' to exit. ${challenge_buttons(model)}")
    }
}

start_challenge : Model, Str -> Model
start_challenge = |model, banner| {
    # Fresh level-1 run, but hint debt and the run count carry over:
    # quitting/restarting never forgives debt or replays variant 0.
    ch = { ..challenge_idle, is_active: Bool.True, variant: challenge_start_variant(model), hint_debt: model.challenge.hint_debt, runs: model.challenge.runs + 1 }
    {
        ..model,
        challenge: ch,
        last_error: "",
        last_msg: "${banner} level=1 lives=3 goal=win>=4/6 -- answer with 'answer <1-4>' or bare 1-4 / a-d, 'hint' costs 25 pts once per round (debt if broke), 'challenge off' exits. ${challenge_hud(ch)} ${challenge_buttons({ ..model, challenge: ch })}",
        steps: model.steps + 1,
    }
}

# `restart` re-runs the current level (viewer session, level, banked
# score, and hint debt preserved; question/option order advances), so
# it cannot farm an easier level or wipe debt. Unlike `challenge`
# mid-run it is never refused, so a ruined run is never a dead end.
# While idle it simply starts a fresh run.
handle_restart : Model, Line.Command -> Model
handle_restart = |model, cmd|
    if has_extra(cmd, 0) {
        reject_extra(model, "restart")
    } else if model.challenge.is_active {
        prev = model.challenge
        ch = { ..challenge_idle, is_active: Bool.True, lives: challenge_lives_for_level(prev.level), banked: prev.banked, level: prev.level, variant: (prev.variant + 1) % 6, hint_debt: prev.hint_debt, runs: prev.runs + 1 }
        {
            ..model,
            challenge: ch,
            last_error: "",
            last_msg: "CHALLENGE RESTART level=${U64.to_str(ch.level)} banked=${U64.to_str(ch.banked)} lives=${U64.to_str(ch.lives)} hint_debt=${U64.to_str(ch.hint_debt)} -- setup preserved, questions rotated, debt not forgiven. ${challenge_hud(ch)} ${challenge_buttons({ ..model, challenge: ch })}",
            steps: model.steps + 1,
        }
    } else {
        start_challenge(model, "CHALLENGE RESTART")
    }

handle_challenge_off : Model, Str -> Model
handle_challenge_off = |model, how| {
    ch = model.challenge
    if ch.is_active {
        idle_ch = { ..challenge_idle, hint_debt: ch.hint_debt, runs: ch.runs, variant: ch.variant }
        {
            ..model,
            challenge: idle_ch,
            last_error: "",
            last_msg: "CHALLENGE OFF (${how}) score=${U64.to_str(challenge_total(ch))} correct=${U64.to_str(ch.correct)}/6 hint_debt=${U64.to_str(ch.hint_debt)} carried over -- back to viewer. ${challenge_buttons({ ..model, challenge: idle_ch })}",
            steps: model.steps + 1,
        }
    } else {
        reject(model, "no_challenge_active", "ERROR: no_challenge_active DANGER: no challenge is running to turn off. ${challenge_buttons(model)}")
    }
}

handle_quit : Model, Line.Command -> Model
handle_quit = |model, cmd|
    if has_extra(cmd, 0) {
        reject_extra(model, "quit")
    } else if model.challenge.is_active {
        handle_challenge_off(model, "quit")
    } else {
        {
            ..model,
            connected: Bool.False,
            host_key_verified: Bool.False,
            kexinit_seen: Bool.False,
            raw_pty_granted: Bool.False,
            surface: "osc133_command_blocks",
            last_error: "",
            last_msg: "BYE ssh-viewer",
            steps: model.steps + 1,
        }
    }

handle_bare_answer : Model, Line.Command, U64 -> Model
handle_bare_answer = |model, cmd, pick|
    if has_extra(cmd, 0) {
        reject_extra(model, "answer <1-4>")
    } else {
        handle_answer(model, pick)
    }

handle_answer_cmd : Model, Line.Command -> Model
handle_answer_cmd = |model, cmd| {
    raw = match Line.arg(cmd, 0) {
        Ok(a) => lowercase_ascii(Line.format_line(a))
        Err(_) => ""
    }
    if has_extra(cmd, 1) {
        reject_extra(model, "answer <1-4>")
    } else if raw == "1" or raw == "a" or raw == "one" {
        handle_answer(model, 1)
    } else if raw == "2" or raw == "b" or raw == "two" {
        handle_answer(model, 2)
    } else if raw == "3" or raw == "c" or raw == "three" {
        handle_answer(model, 3)
    } else if raw == "4" or raw == "d" or raw == "four" {
        handle_answer(model, 4)
    } else {
        reject(model, "invalid_answer", "ERROR: invalid_answer DANGER: '${raw}' is not an option -- use 'answer <1-4>' or bare 1-4 / a-d; the round did not advance. ${challenge_buttons(model)}")
    }
}

handle_answer : Model, U64 -> Model
handle_answer = |model, pick| {
    ch = model.challenge
    if !ch.is_active {
        reject(model, "no_challenge_active", "ERROR: no_challenge_active DANGER: no challenge is running -- type 'challenge' to start. ${challenge_buttons(model)}")
    } else if ch.is_over {
        reject(model, "challenge_over", "ERROR: challenge_over DANGER: this run is finished -- 'next' for a harder run or 'challenge' to restart. ${challenge_banner(ch)} ${challenge_buttons(model)}")
    } else {
        q = challenge_q(ch)
        offset = ch.variant % 4
        right_orig = challenge_correct_idx(q)
        right = ((right_orig + 3 - offset) % 4) + 1
        is_right = ((pick - 1 + offset) % 4) + 1 == right_orig
        points = if is_right { (100 + 25 * ch.streak) * ch.level } else { 0 }
        # Earned points repay hint debt before they add to the score.
        repaid = if points >= ch.hint_debt { ch.hint_debt } else { points }
        next_correct = if is_right { ch.correct + 1 } else { ch.correct }
        next_lives = if is_right { ch.lives } else if ch.lives > 0 { ch.lives - 1 } else { 0 }
        next_streak = if is_right { ch.streak + 1 } else { 0 }
        next_best = if next_streak > ch.best_streak { next_streak } else { ch.best_streak }
        finished = ch.round >= 6 or next_lives == 0
        won = finished and ch.round >= 6 and next_correct >= 4
        next_ch = {
            ..ch,
            is_over: finished,
            is_won: won,
            round: if finished { ch.round } else { ch.round + 1 },
            correct: next_correct,
            lives: next_lives,
            streak: next_streak,
            best_streak: next_best,
            score: ch.score + points - repaid,
            hint_debt: ch.hint_debt - repaid,
        }
        verdict = if is_right {
            "CORRECT +${U64.to_str(points)} pts. ${challenge_explain(q)}"
        } else {
            "WRONG (answer was ${U64.to_str(right)}) -1 life. ${challenge_explain(q)}"
        }
        tail = if finished {
            " ${challenge_banner(next_ch)} ${challenge_buttons({ ..model, challenge: next_ch })}"
        } else {
            " ${challenge_hud(next_ch)}"
        }
        {
            ..model,
            challenge: next_ch,
            last_error: "",
            last_msg: "${verdict}${tail}",
            steps: model.steps + 1,
        }
    }
}

handle_hint : Model, Line.Command -> Model
handle_hint = |model, cmd| {
    ch = model.challenge
    if has_extra(cmd, 0) {
        reject_extra(model, "hint")
    } else if !ch.is_active {
        reject(model, "no_challenge_active", "ERROR: no_challenge_active DANGER: no challenge is running -- type 'challenge' to start. ${challenge_buttons(model)}")
    } else if ch.is_over {
        reject(model, "challenge_over", "ERROR: challenge_over DANGER: this run is finished -- 'next' for a harder run or 'challenge' to restart. ${challenge_banner(ch)} ${challenge_buttons(model)}")
    } else if ch.hint_round == ch.round {
        reject(model, "hint_already_used", "ERROR: hint_already_used DANGER: one hint per round, and this round's hint is spent -- answer 1-4. ${challenge_hud(ch)} ${challenge_buttons(model)}")
    } else if ch.score < challenge_hint_cost(ch) and ch.hint_debt >= 150 * ch.level {
        reject(model, "hint_debt_cap", "ERROR: hint_debt_cap DANGER: hint debt is capped at ${U64.to_str(150 * ch.level)} pts at this level -- earn points to repay it before borrowing another hint. ${challenge_hud(ch)} ${challenge_buttons(model)}")
    } else {
        cost = challenge_hint_cost(ch)
        paid = if ch.score >= cost { cost } else { ch.score }
        next_ch = {
            ..ch,
            score: ch.score - paid,
            hint_debt: ch.hint_debt + (cost - paid),
            hints_used: ch.hints_used + 1,
            hint_round: ch.round,
        }
        {
            ..model,
            challenge: next_ch,
            last_error: "",
            last_msg: "HINT (-${U64.to_str(cost)} pts) score=${U64.to_str(challenge_total(next_ch))}: ${challenge_hint(challenge_q(ch))} ${challenge_hud(next_ch)}",
            steps: model.steps + 1,
        }
    }
}

handle_next : Model, Line.Command -> Model
handle_next = |model, cmd| {
    ch = model.challenge
    if has_extra(cmd, 0) {
        reject_extra(model, "next")
    } else if !ch.is_active {
        reject(model, "no_challenge_active", "ERROR: no_challenge_active DANGER: no challenge is running -- type 'challenge' to start. ${challenge_buttons(model)}")
    } else if !ch.is_over {
        reject(model, "next_available_after_game_over", "ERROR: next_available_after_game_over DANGER: finish this run first ('challenge off' exits, 'restart' starts over). ${challenge_hud(ch)} ${challenge_buttons(model)}")
    } else if ch.level >= 20 {
        reject(model, "max_level_reached", "ERROR: max_level_reached DANGER: level 20 is the summit -- 'challenge' restarts at level 1 with the final score ${U64.to_str(challenge_total(ch))} banked in glory. ${challenge_buttons(model)}")
    } else {
        next_level = ch.level + 1
        next_ch = {
            ..challenge_idle,
            is_active: Bool.True,
            lives: challenge_lives_for_level(next_level),
            banked: ch.banked + ch.score,
            level: next_level,
            variant: (ch.variant + 1) % 6,
            hint_debt: ch.hint_debt,
            runs: ch.runs + 1,
        }
        {
            ..model,
            challenge: next_ch,
            last_error: "",
            last_msg: "CHALLENGE NEXT level=${U64.to_str(next_level)} banked=${U64.to_str(next_ch.banked)} lives=${U64.to_str(next_ch.lives)} hint_cost=${U64.to_str(challenge_hint_cost(next_ch))} pts -- harder run, rotated questions, same goal win>=4/6. ${challenge_hud(next_ch)} ${challenge_buttons({ ..model, challenge: next_ch })}",
            steps: model.steps + 1,
        }
    }
}

# Questions are grounded in SSH as implemented/documented by this app:
# the SHA256: host-key fingerprint pin / known_hosts store and its loud
# host_key_mismatch refusal are this viewer's own behaviour; the rest is
# standard SSH (RFC 4250-4254) as summarised in the README challenge section.
# Question order rotates by variant (see challenge_q); answers are
# deliberately not listed here or in the README.

challenge_question : U64 -> Str
challenge_question = |round|
    if round == 1 {
        "What is the default TCP port an SSH server listens on?"
    } else if round == 2 {
        "This viewer pins host keys (host -> SHA256:... fingerprint, the known_hosts idea). A host presents a fingerprint that does NOT match the pinned one. What happens?"
    } else if round == 3 {
        "Which of these is the modern, compact SSH public-key type you would generate today (ssh-keygen -t ...)?"
    } else if round == 4 {
        "Which of these is NOT an SSH user-authentication method?"
    } else if round == 5 {
        "Once the encrypted SSH connection is up, what do SSH channels provide?"
    } else {
        "Why is SSH agent forwarding to an untrusted host dangerous?"
    }

challenge_option : U64, U64 -> Str
challenge_option = |round, idx|
    if round == 1 {
        if idx == 1 { "21" } else if idx == 2 { "22" } else if idx == 3 { "23" } else { "443" }
    } else if round == 2 {
        if idx == 1 {
            "Accept it and silently overwrite the pinned fingerprint"
        } else if idx == 2 {
            "Warn, but connect anyway with host_key_verified=true"
        } else if idx == 3 {
            "Refuse the connection: host_key_mismatch (possible man-in-the-middle)"
        } else {
            "Delete your own private key and retry"
        }
    } else if round == 3 {
        if idx == 1 {
            "ed25519"
        } else if idx == 2 {
            "des"
        } else if idx == 3 {
            "md5"
        } else {
            "rsa with a 512-bit key"
        }
    } else if round == 4 {
        if idx == 1 {
            "publickey (sign a challenge with your private key)"
        } else if idx == 2 {
            "password"
        } else if idx == 3 {
            "keyboard-interactive"
        } else {
            "agent forwarding"
        }
    } else if round == 5 {
        if idx == 1 {
            "A fresh TCP connection and handshake for every shell or forwarded port"
        } else if idx == 2 {
            "Multiple logical streams multiplexed over the one encrypted connection (shells, exec, port forwarding)"
        } else if idx == 3 {
            "A way to skip host-key verification after login"
        } else {
            "The ID_DISPLAY alternate/primary/text screen modes"
        }
    } else {
        if idx == 1 {
            "The remote host copies your private key files off your machine"
        } else if idx == 2 {
            "It turns off encryption for the rest of the session"
        } else if idx == 3 {
            "While you are connected, the remote host can ask your agent to sign and authenticate as you to other hosts"
        } else {
            "It deletes your known_hosts entries"
        }
    }

challenge_correct_idx : U64 -> U64
challenge_correct_idx = |round|
    if round == 1 {
        2
    } else if round == 2 {
        3
    } else if round == 3 {
        1
    } else if round == 4 {
        4
    } else if round == 5 {
        2
    } else {
        3
    }

challenge_hint : U64 -> Str
challenge_hint = |round|
    if round == 1 {
        "It sits between FTP control (21) and Telnet (23)."
    } else if round == 2 {
        "This app's error string for exactly this case is host_key_mismatch, and it never connects."
    } else if round == 3 {
        "Two of the options are not key types at all, and a 512-bit RSA key is far too weak."
    } else if round == 4 {
        "One option forwards signing requests to your local agent; it authenticates nobody by itself."
    } else if round == 5 {
        "Think multiplexing: one connection, many streams -- like this app's separate OSC 133 command blocks vs a raw PTY."
    } else {
        "The private keys never leave your machine -- the risk is who gets to use the agent while the socket is forwarded."
    }

challenge_explain : U64 -> Str
challenge_explain = |round|
    if round == 1 {
        "SSH servers listen on TCP 22 by default."
    } else if round == 2 {
        "A changed host key is refused (host_key_mismatch) until you verify and re-pin it; silently accepting it would defeat known_hosts."
    } else if round == 3 {
        "ed25519 is the modern default choice; ecdsa and larger rsa keys also exist, des/md5 are not SSH key types."
    } else if round == 4 {
        "publickey, password, and keyboard-interactive authenticate you; agent forwarding only relays signing requests."
    } else if round == 5 {
        "Channels multiplex shells, exec commands, and forwarded ports over the single encrypted connection."
    } else {
        "A forwarded agent can be used by the remote host to authenticate as you elsewhere while connected, even though the keys themselves are never copied."
    }

format_osc133_block : CommandBlock -> Str
format_osc133_block = |blk| {
    RocJson.encode_or(
        RocJson.Object([
            { key: "surface", value: RocJson.String("osc133") },
            { key: "command", value: RocJson.String(Line.sanitize(blk.command)) },
            { key: "exit_status", value: RocJson.Number(U64.to_str(blk.exit_status)) },
            { key: "raw_pty_granted", value: RocJson.Bool(blk.raw_pty_granted) },
            {
                key: "markers",
                value: RocJson.Object([
                    { key: "prompt_start", value: RocJson.String("133;A") },
                    { key: "cmd_start", value: RocJson.String("133;B") },
                    { key: "cmd_exec", value: RocJson.String("133;C") },
                    { key: "cmd_done", value: RocJson.String("133;D;${U64.to_str(blk.exit_status)}") },
                ]),
            },
        ]),
    "{}")
}

# --- Host-Key Store Helpers ------------------------------------------------

find_host_key : List(HostKeyEntry), Str -> Try(Str, [NotFound])
find_host_key = |hosts, target| match List.find_first(hosts, |h| h.host == target) {
    Ok(entry) => Ok(entry.fingerprint)
    Err(_) => Err(NotFound)
}

upsert_host_key : List(HostKeyEntry), Str, Str -> List(HostKeyEntry)
upsert_host_key = |hosts, host, fp| {
    if List.any(hosts, |h| h.host == host) {
        List.map(hosts, |h| if h.host == host { { host: host, fingerprint: fp } } else { h })
    } else {
        appended = List.append(hosts, { host: host, fingerprint: fp })
        len = List.len(appended)
        if len > 32 {
            List.sublist(appended, { start: len - 32, len: 32 })
        } else {
            appended
        }
    }
}

append_block_capped : List(CommandBlock), CommandBlock, U64 -> List(CommandBlock)
append_block_capped = |xs, item, cap| {
    appended = List.append(xs, item)
    len = List.len(appended)
    if len > cap {
        List.sublist(appended, { start: len - cap, len: cap })
    } else {
        appended
    }
}

# --- Semantic JSON v1 View / Layout ----------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w_str = U64.to_str(if width == 0 { 80 } else { width })
    h_str = U64.to_str(if height == 0 { 24 } else { height })
    status_alert = if model.last_error != "" {
        Ui.alert("error", "ERROR: ${model.last_error}")
    } else if model.connected {
        Ui.alert("success", "Verified SSH-2.0 session on ${model.host} (${model.surface})")
    } else {
        Ui.alert("info", "RFC 4253 ${model.banner} ready (ID_DISPLAY=${model.display_mode})")
    }

    proto_table = Ui.table_with_caps("SSH-2.0 Handshake & Capabilities (#5902)", Ui.default_table_caps, [
        Ui.row([Ui.header_cell("Property"), Ui.header_cell("Value")]),
        Ui.row([Ui.data_cell("Banner"), Ui.data_cell(model.banner)]),
        Ui.row([Ui.data_cell("SSH_MSG_KEXINIT (20)"), Ui.data_cell("${bool_str(model.kexinit_seen)} (${model.handshake_state})")]),
        Ui.row([Ui.data_cell("Host Key Verified"), Ui.data_cell(bool_str(model.host_key_verified))]),
        Ui.row([Ui.data_cell("ID_DISPLAY"), Ui.data_cell(model.display_mode)]),
        Ui.row([Ui.data_cell("Surface"), Ui.data_cell(model.surface)]),
        Ui.row([Ui.data_cell("Raw PTY Granted"), Ui.data_cell("${bool_str(model.raw_pty_granted)} (instance_bound=${bool_str(model.instance_bound)})")]),
    ])

    host_items = if List.is_empty(model.known_hosts) {
        [Ui.item_text("(no pinned host keys)")]
    } else {
        List.map(model.known_hosts, |h| Ui.item_text("${h.host} -> ${h.fingerprint}"))
    }

    block_items = if List.is_empty(model.command_blocks) {
        [Ui.item_text("(no OSC 133 command blocks executed)")]
    } else {
        List.map(model.command_blocks, |b| Ui.item_text("[133;A/B/C/D;${U64.to_str(b.exit_status)}] ${b.command}"))
    }

    status_bar = Ui.status_bar_text(
        "ssh",
        "banner=${model.banner} display=${model.display_mode} surface=${model.surface} raw_pty=${bool_str(model.raw_pty_granted)} vp=${w_str}x${h_str}",
    )

    root = Ui.document([
        Ui.page("SSH Viewer", [
            Ui.heading(1, "SSH Viewer (RFC 4253 / #5902)"),
            status_alert,
            Ui.text(model.last_msg),
            Ui.panel("Session & Capability State", [proto_table]),
            Ui.split("h", [50, 50], [
                Ui.panel("Pinned Host Keys", [Ui.list("unordered", host_items)]),
                Ui.panel("OSC 133 Command Blocks", [Ui.list("ordered", block_items)]),
            ]),
            Ui.panel("Arcade Challenge", [Ui.text(challenge_panel_text(model))]),
            status_bar,
        ]),
    ])

    # Actions mirror the declared Buttons row for the current state, so
    # every offered button is a command that works right now.
    actions = if model.challenge.is_active and !model.challenge.is_over {
        if model.challenge.hint_round == model.challenge.round {
            [
                Ui.action("answer_1", "answer 1", "[answer 1]"),
                Ui.action("answer_2", "answer 2", "[answer 2]"),
                Ui.action("answer_3", "answer 3", "[answer 3]"),
                Ui.action("answer_4", "answer 4", "[answer 4]"),
                Ui.action("help", "help", "[help]"),
                Ui.action("challenge_off", "challenge off", "[challenge off]"),
            ]
        } else {
            [
                Ui.action("answer_1", "answer 1", "[answer 1]"),
                Ui.action("answer_2", "answer 2", "[answer 2]"),
                Ui.action("answer_3", "answer 3", "[answer 3]"),
                Ui.action("answer_4", "answer 4", "[answer 4]"),
                Ui.action("hint", "hint", "[hint]"),
                Ui.action("help", "help", "[help]"),
                Ui.action("challenge_off", "challenge off", "[challenge off]"),
            ]
        }
    } else if model.challenge.is_active and model.challenge.level >= 20 {
        [
            Ui.action("challenge", "challenge", "[challenge]"),
            Ui.action("help", "help", "[help]"),
            Ui.action("challenge_off", "challenge off", "[challenge off]"),
        ]
    } else if model.challenge.is_active {
        [
            Ui.action("next", "next", "[next]"),
            Ui.action("challenge", "challenge", "[challenge]"),
            Ui.action("help", "help", "[help]"),
            Ui.action("challenge_off", "challenge off", "[challenge off]"),
        ]
    } else if model.connected {
        [
            Ui.action("challenge", "challenge", "[challenge]"),
            Ui.action("help", "help", "[help]"),
            Ui.action("status", "status", "[status]"),
            Ui.action("exec_ls", "exec ls -la", "[exec ls -la]"),
            Ui.action("display_text", "display text", "[display text]"),
            Ui.action("disconnect", "disconnect", "[disconnect]"),
        ]
    } else {
        [
            Ui.action("challenge", "challenge", "[challenge]"),
            Ui.action("help", "help", "[help]"),
            Ui.action("status", "status", "[status]"),
            Ui.action("exec_ls", "exec ls -la", "[exec ls -la]"),
            Ui.action("display_text", "display text", "[display text]"),
        ]
    }
    doc = Ui.doc("SSH Viewer", root, actions)
    Ui.render_json(doc)
}

# --- Escape-Free Stdio View ------------------------------------------------

stdio_view : Model -> Str
stdio_view = |model| {
    host_s = if model.host == "" { "-" } else { model.host }
    header = "SSH banner=${model.banner} connected=${bool_str(model.connected)} host=${host_s} kexinit=${bool_str(model.kexinit_seen)} verified=${bool_str(model.host_key_verified)} display=${model.display_mode} surface=${model.surface} raw_pty=${bool_str(model.raw_pty_granted)}"
    Line.format_lines([header, model.last_msg, challenge_panel_text(model)])
}

# --- Records, Snapshot, Restore --------------------------------------------

records : Model -> Str
records = |model| {
    hosts_j = List.map(model.known_hosts, |h| {
        RocJson.Object([
            { key: "host", value: RocJson.String(h.host) },
            { key: "fingerprint", value: RocJson.String(h.fingerprint) },
        ])
    })
    blocks_j = List.map(model.command_blocks, |b| {
        RocJson.Object([
            { key: "surface", value: RocJson.String("osc133") },
            { key: "command", value: RocJson.String(b.command) },
            { key: "exit_status", value: RocJson.Number(U64.to_str(b.exit_status)) },
            { key: "raw_pty_granted", value: RocJson.Bool(b.raw_pty_granted) },
            {
                key: "markers",
                value: RocJson.Object([
                    { key: "prompt_start", value: RocJson.String("133;A") },
                    { key: "cmd_start", value: RocJson.String("133;B") },
                    { key: "cmd_exec", value: RocJson.String("133;C") },
                    { key: "cmd_done", value: RocJson.String("133;D;${U64.to_str(b.exit_status)}") },
                ]),
            },
        ])
    })
    base_fields = [
        { key: "app_id", value: RocJson.String("ssh-viewer") },
        { key: "banner", value: RocJson.String(model.banner) },
        { key: "protocol_version", value: RocJson.String(model.protocol_version) },
        { key: "kexinit_code", value: RocJson.Number(U64.to_str(model.kexinit_code)) },
        { key: "kexinit_seen", value: RocJson.Bool(model.kexinit_seen) },
        { key: "handshake_state", value: RocJson.String(model.handshake_state) },
        { key: "connected", value: RocJson.Bool(model.connected) },
        { key: "host", value: RocJson.String(model.host) },
        { key: "host_key_verified", value: RocJson.Bool(model.host_key_verified) },
        { key: "known_hosts", value: RocJson.Array(hosts_j) },
        { key: "display_mode", value: RocJson.String(model.display_mode) },
        { key: "surface", value: RocJson.String(model.surface) },
        { key: "raw_pty_granted", value: RocJson.Bool(model.raw_pty_granted) },
        { key: "instance_bound", value: RocJson.Bool(model.instance_bound) },
        { key: "command_blocks", value: RocJson.Array(blocks_j) },
        { key: "last_error", value: RocJson.String(model.last_error) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    ]
    # Challenge state appears in records only while a challenge is active
    # or carried debt/run-count remains, so fresh idle records stay
    # byte-identical to the viewer-only format.
    with_challenge = if model.challenge.is_active or model.challenge.hint_debt > 0 or model.challenge.runs > 0 {
        List.append(base_fields, { key: "challenge", value: challenge_json(model.challenge) })
    } else {
        base_fields
    }
    fields = if model.seed != 0 {
        List.append(with_challenge, { key: "seed", value: RocJson.Number(U64.to_str(model.seed)) })
    } else {
        with_challenge
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

challenge_json : ChallengeState -> RocJson
challenge_json = |ch|
    RocJson.Object([
        { key: "active", value: RocJson.Bool(ch.is_active) },
        { key: "over", value: RocJson.Bool(ch.is_over) },
        { key: "won", value: RocJson.Bool(ch.is_won) },
        { key: "round", value: RocJson.Number(U64.to_str(ch.round)) },
        { key: "correct", value: RocJson.Number(U64.to_str(ch.correct)) },
        { key: "lives", value: RocJson.Number(U64.to_str(ch.lives)) },
        { key: "streak", value: RocJson.Number(U64.to_str(ch.streak)) },
        { key: "best_streak", value: RocJson.Number(U64.to_str(ch.best_streak)) },
        { key: "score", value: RocJson.Number(U64.to_str(ch.score)) },
        { key: "banked", value: RocJson.Number(U64.to_str(ch.banked)) },
        { key: "total", value: RocJson.Number(U64.to_str(challenge_total(ch))) },
        { key: "level", value: RocJson.Number(U64.to_str(ch.level)) },
        { key: "hints_used", value: RocJson.Number(U64.to_str(ch.hints_used)) },
        { key: "variant", value: RocJson.Number(U64.to_str(ch.variant)) },
        { key: "hint_round", value: RocJson.Number(U64.to_str(ch.hint_round)) },
        { key: "hint_debt", value: RocJson.Number(U64.to_str(ch.hint_debt)) },
        { key: "runs", value: RocJson.Number(U64.to_str(ch.runs)) },
        { key: "grade", value: RocJson.String(challenge_grade(ch)) },
    ])

snapshot : Model -> Str
snapshot = |model| {
    hosts_j = List.map(model.known_hosts, |h| {
        RocJson.Object([
            { key: "host", value: RocJson.String(h.host) },
            { key: "fingerprint", value: RocJson.String(h.fingerprint) },
        ])
    })
    blocks_j = List.map(model.command_blocks, |b| {
        RocJson.Object([
            { key: "command", value: RocJson.String(b.command) },
            { key: "exit_status", value: RocJson.Number(U64.to_str(b.exit_status)) },
            { key: "raw_pty_granted", value: RocJson.Bool(b.raw_pty_granted) },
        ])
    })
    base_fields = [
        { key: "v", value: RocJson.String("SSH1") },
        { key: "kexinit_seen", value: RocJson.Bool(model.kexinit_seen) },
        { key: "handshake_state", value: RocJson.String(model.handshake_state) },
        { key: "connected", value: RocJson.Bool(model.connected) },
        { key: "host", value: RocJson.String(model.host) },
        { key: "host_key_verified", value: RocJson.Bool(model.host_key_verified) },
        { key: "known_hosts", value: RocJson.Array(hosts_j) },
        { key: "display_mode", value: RocJson.String(model.display_mode) },
        { key: "surface", value: RocJson.String(model.surface) },
        { key: "raw_pty_granted", value: RocJson.Bool(model.raw_pty_granted) },
        { key: "instance_bound", value: RocJson.Bool(model.instance_bound) },
        { key: "command_blocks", value: RocJson.Array(blocks_j) },
        { key: "last_error", value: RocJson.String(model.last_error) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    ]
    # Challenge state is appended only while active or carrying debt/run
    # count; a fresh idle snapshot is byte-identical to the legacy SSH1
    # format, and legacy snapshots (no "challenge" key) restore idle.
    with_challenge = if model.challenge.is_active or model.challenge.hint_debt > 0 or model.challenge.runs > 0 {
        List.append(base_fields, { key: "challenge", value: challenge_json(model.challenge) })
    } else {
        base_fields
    }
    fields = if model.seed != 0 {
        List.append(with_challenge, { key: "seed", value: RocJson.Number(U64.to_str(model.seed)) })
    } else {
        with_challenge
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "SSH1" {
            init(0)
        } else {
            dm_raw = RocJson.get_string_or(obj, "display_mode", "text")
            dm = if dm_raw == "alternate" or dm_raw == "primary" or dm_raw == "text" { dm_raw } else { "text" }
            surf_raw = RocJson.get_string_or(obj, "surface", "osc133_command_blocks")
            conn = RocJson.get_bool_or(obj, "connected", Bool.False)
            raw_granted = conn and RocJson.get_bool_or(obj, "raw_pty_granted", Bool.False)
            surf = if surf_raw == "raw_pty" and raw_granted { "raw_pty" } else { "osc133_command_blocks" }
            {
                banner: "SSH-2.0-id-ssh-viewer",
                protocol_version: "2.0",
                kexinit_code: 20,
                kexinit_seen: RocJson.get_bool_or(obj, "kexinit_seen", Bool.False),
                handshake_state: RocJson.get_string_or(obj, "handshake_state", "idle"),
                connected: conn,
                host: RocJson.get_string_or(obj, "host", ""),
                host_key_verified: conn and RocJson.get_bool_or(obj, "host_key_verified", Bool.False),
                known_hosts: decode_known_hosts(obj),
                display_mode: dm,
                surface: surf,
                raw_pty_granted: raw_granted,
                instance_bound: RocJson.get_bool_or(obj, "instance_bound", Bool.True),
                command_blocks: decode_blocks(obj),
                last_error: RocJson.get_string_or(obj, "last_error", ""),
                last_msg: RocJson.get_string_or(obj, "last_msg", "READY ssh-viewer banner=SSH-2.0-id-ssh-viewer display=text surface=osc133_command_blocks"),
                steps: json_u64_or(obj, "steps", 0),
                seed: json_u64_or(obj, "seed", 0),
                challenge: decode_challenge(obj),
            }
        }
}

decode_known_hosts : RocJson -> List(HostKeyEntry)
decode_known_hosts = |obj| match RocJson.get(obj, "known_hosts") {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.fold(items, [], |acc, it| {
            h = RocJson.get_string_or(it, "host", "")
            fp = RocJson.get_string_or(it, "fingerprint", "")
            if h != "" and fp != "" and List.len(acc) < 32 {
                List.append(acc, { host: h, fingerprint: fp })
            } else {
                acc
            }
        })
        Err(_) => []
    }
    Err(_) => []
}

decode_blocks : RocJson -> List(CommandBlock)
decode_blocks = |obj| match RocJson.get(obj, "command_blocks") {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.fold(items, [], |acc, it| {
            c = RocJson.get_string_or(it, "command", "")
            if c != "" and List.len(acc) < 16 {
                List.append(acc, {
                    command: c,
                    exit_status: json_u64_or(it, "exit_status", 0),
                    raw_pty_granted: RocJson.get_bool_or(it, "raw_pty_granted", Bool.False),
                })
            } else {
                acc
            }
        })
        Err(_) => []
    }
    Err(_) => []
}

# Legacy snapshots have no "challenge" key and restore challenge-idle.
# A present challenge is clamped to states reachable in real play, so a
# forged snapshot cannot mint score/banked/level/lives or a win that was
# never earned: level <= 20, score <= perfect-run 975*level, banked <=
# the most 19 perfect banked runs could hold, lives <= the level's
# starting lives, streaks <= correct, hints <= 6, debt <= 3000 (the
# level-20 cap; carried debt can exceed a lower level's cap), and
# `won` only for a finished round-6 run with >= 4 correct.
decode_challenge : RocJson -> ChallengeState
decode_challenge = |obj| match RocJson.get(obj, "challenge") {
    Err(_) => challenge_idle
    Ok(ch) =>
        if !RocJson.get_bool_or(ch, "active", Bool.False) {
            # Idle but carrying hint debt / run count (additive keys):
            # preserve exactly those, clamped; everything else idle.
            { ..challenge_idle, variant: clamp_u64(json_u64_or(ch, "variant", 0), 0, 5), hint_debt: clamp_u64(json_u64_or(ch, "hint_debt", 0), 0, 3000), runs: clamp_u64(json_u64_or(ch, "runs", 0), 0, 1000000) }
        } else {
            level = clamp_u64(json_u64_or(ch, "level", 1), 1, 20)
            round = clamp_u64(json_u64_or(ch, "round", 1), 1, 6)
            correct = clamp_u64(json_u64_or(ch, "correct", 0), 0, round)
            lives = clamp_u64(json_u64_or(ch, "lives", 3), 0, challenge_lives_for_level(level))
            is_over = RocJson.get_bool_or(ch, "over", Bool.False) or lives == 0
            {
                is_active: Bool.True,
                is_over: is_over,
                is_won: is_over and round >= 6 and correct >= 4 and RocJson.get_bool_or(ch, "won", Bool.False),
                round: round,
                correct: correct,
                lives: lives,
                streak: clamp_u64(json_u64_or(ch, "streak", 0), 0, correct),
                best_streak: clamp_u64(json_u64_or(ch, "best_streak", 0), 0, correct),
                score: clamp_u64(json_u64_or(ch, "score", 0), 0, 975 * level),
                banked: clamp_u64(json_u64_or(ch, "banked", 0), 0, 975 * 190),
                level: level,
                hints_used: clamp_u64(json_u64_or(ch, "hints_used", 0), 0, 6),
                variant: clamp_u64(json_u64_or(ch, "variant", 0), 0, 5),
                hint_round: clamp_u64(json_u64_or(ch, "hint_round", 0), 0, 6),
                hint_debt: clamp_u64(json_u64_or(ch, "hint_debt", 0), 0, 3000),
                runs: clamp_u64(json_u64_or(ch, "runs", 0), 0, 1000000),
            }
        }
}

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

# --- Wasm32-Safe Helpers ---------------------------------------------------

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

is_bool_word : Str -> Bool
is_bool_word = |v| {
    low = lowercase_ascii(v)
    low == "true" or low == "false" or low == "1" or low == "0" or low == "yes" or low == "no" or low == "on" or low == "off"
}

param_key_at : Line.Command, U64 -> Str
param_key_at = |cmd, idx| match List.get(cmd.params, idx) {
    Ok(prm) => prm.key
    Err(_) => ""
}

# Unknown, duplicated, or non-boolean connect params are rejected outright
# instead of being silently ignored / defaulted.
connect_params_bad : Line.Command -> Bool
connect_params_bad = |cmd|
    List.len(cmd.params) > 2
    or List.any(cmd.params, |prm| !((prm.key == "raw_pty" or prm.key == "grant_pty") and is_bool_word(prm.value)))
    or (List.len(cmd.params) == 2 and param_key_at(cmd, 0) == param_key_at(cmd, 1))

parse_bool_param : Line.Command, Str, Bool -> Bool
parse_bool_param = |cmd, key, fallback| match Line.param(cmd, key) {
    Ok(v) => {
        low = lowercase_ascii(v)
        if low == "true" or low == "1" or low == "yes" or low == "on" {
            Bool.True
        } else if low == "false" or low == "0" or low == "no" or low == "off" {
            Bool.False
        } else {
            fallback
        }
    }
    Err(_) => fallback
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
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

# 1. RFC 4253 banner, KEXINIT (20), host-key pin & match verification
expect {
    m0 = init(0)
    m1 = update(m0, 1, "pin dev.internal SHA256:abc123fingerprint")
    m2 = update(m1, 1, "connect dev.internal SHA256:abc123fingerprint")
    m2.banner == "SSH-2.0-id-ssh-viewer"
    and m2.kexinit_code == 20
    and m2.kexinit_seen
    and m2.connected
    and m2.host_key_verified
    and m2.surface == "osc133_command_blocks"
    and !m2.raw_pty_granted
    and m2.instance_bound
}

# 2. Host-key mismatch loudly rejected with exact host_key_mismatch and
# zero session-state change
expect {
    m0 = init(0)
    m1 = update(m0, 1, "pin dev.internal SHA256:expectedkey")
    m2 = update(m1, 1, "connect dev.internal SHA256:tamperedkey")
    !m2.connected
    and !m2.host_key_verified
    and m2.last_error == "host_key_mismatch"
    and m2.handshake_state == "idle"
    and Str.contains(m2.last_msg, "host_key_mismatch")
}

# 3. ID_DISPLAY valid modes (alternate, primary, text) + invalid mode error
expect {
    m0 = init(0)
    m1 = update(m0, 1, "display alternate")
    m2 = update(m1, 1, "display primary")
    m3 = update(m2, 1, "display text")
    m_bad = update(m3, 1, "display bogus-mode")
    m0.display_mode == "text"
    and m1.display_mode == "alternate"
    and m2.display_mode == "primary"
    and m3.display_mode == "text"
    and m_bad.display_mode == "text"
    and m_bad.last_msg == "ERROR: unknown_display_mode"
    and m_bad.last_error == "unknown_display_mode"
}

# 4. #5902 OSC 133 JSON command block with exact markers and ZERO ESC bytes
expect {
    m0 = init(0)
    m1 = update(m0, 1, "exec ls -la")
    expected = "{\"surface\":\"osc133\",\"command\":\"ls -la\",\"exit_status\":0,\"raw_pty_granted\":false,\"markers\":{\"prompt_start\":\"133;A\",\"cmd_start\":\"133;B\",\"cmd_exec\":\"133;C\",\"cmd_done\":\"133;D;0\"}}"
    sv = stdio_view(m1)
    m1.last_msg == expected
    and Str.contains(sv, expected)
    and !Line.has_escape(m1.last_msg)
    and !Line.has_escape(sv)
}

# 5. #5902 pty raw without grant refused with ERROR: raw_pty_capability_required
expect {
    m0 = init(0)
    m1 = update(m0, 1, "pty raw")
    m2 = update(m0, 1, "connect dev.internal SHA256:k1 raw_pty=true grant_pty=false")
    m3 = update(m0, 1, "connect dev.internal SHA256:k1 raw_pty=true grant_pty=true")
    m1.last_msg == "ERROR: raw_pty_capability_required"
    and !m1.raw_pty_granted
    and m2.last_msg == "ERROR: raw_pty_capability_required"
    and !m2.connected
    and !m2.raw_pty_granted
    and m3.connected
    and m3.raw_pty_granted
    and m3.surface == "raw_pty"
}

# 6. Semantic JSON v1 view/layout, valid JSON records, empty wants
expect {
    m0 = init(0)
    m1 = update(m0, 1, "exec uname -a")
    v = view(m1)
    l = layout(m1, 100, 30)
    r = records(m1)
    Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(l, "\"kind\":\"semantic\"")
    and Str.contains(r, "\"app_id\":\"ssh-viewer\"")
    and Str.contains(r, "\"banner\":\"SSH-2.0-id-ssh-viewer\"")
    and wants(m1) == "{}"
    and !Line.has_escape(v)
}

# 7. Snapshot / restore round-trip identity & malformed restore totality
expect {
    m0 = init(0)
    m1 = update(m0, 1, "pin host1 SHA256:fp1")
    m2 = update(m1, 1, "connect host1 SHA256:fp1")
    m3 = update(m2, 1, "exec echo hello")
    s1 = snapshot(m3)
    rt = restore(s1)
    bad = restore("<<<corrupt-snapshot>>>")
    snapshot(rt) == s1
    and records(rt) == records(m3)
    and view(rt) == view(m3)
    and snapshot(bad) == snapshot(init(0))
}

# 8. Challenge WIN path to completion: correct answers 2,3,1,4,2,3 via a
# mix of `answer <n>` and bare digits; perfect streak scores
# 100+125+150+175+200+225 = 975 for grade S. Button row + HUD in view.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "challenge")
    v1 = view(m1)
    sv1 = stdio_view(m1)
    m2 = update(m1, 1, "answer 2")
    m3 = update(m2, 1, "3")
    m4 = update(m3, 1, "answer 1")
    m5 = update(m4, 1, "4")
    m6 = update(m5, 1, "answer 2")
    m7 = update(m6, 1, "answer 3")
    m1.challenge.is_active
    and m1.challenge.round == 1
    and m1.challenge.lives == 3
    and Str.contains(v1, "Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [hint] [help] [challenge off]")
    and Str.contains(v1, "goal=win>=4/6")
    and Str.contains(sv1, "Q1/6:")
    and Str.contains(sv1, "streak=0")
    and m7.challenge.is_over
    and m7.challenge.is_won
    and m7.challenge.correct == 6
    and m7.challenge.lives == 3
    and m7.challenge.streak == 6
    and m7.challenge.score == 975
    and Str.contains(m7.last_msg, "CHALLENGE WIN")
    and Str.contains(m7.last_msg, "grade=S")
    and Str.contains(view(m7), "Buttons: [next] [challenge] [help] [challenge off]")
}

# 9. Challenge LOSE path to completion: three wrong answers spend all
# 3 lives (DANGER warning on the last life) and end the run early.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "challenge")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    sv3 = stdio_view(m3)
    m4 = update(m3, 1, "answer 2")
    m2.challenge.lives == 2
    and m2.challenge.round == 2
    and m2.challenge.streak == 0
    and Str.contains(m2.last_msg, "WRONG (answer was 2)")
    and m3.challenge.lives == 1
    and Str.contains(sv3, "DANGER: last life!")
    and Str.contains(view(m3), "DANGER: last life!")
    and m4.challenge.is_over
    and !m4.challenge.is_won
    and m4.challenge.lives == 0
    and m4.challenge.correct == 0
    and Str.contains(m4.last_msg, "CHALLENGE LOSE")
    and Str.contains(m4.last_msg, "grade=F")
}

# 10. Hint costs 25 pts without advancing; `next` is refused mid-game;
# snapshot round-trips mid-challenge; legacy snapshot restores exactly.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "challenge")
    m2 = update(m1, 1, "answer 2")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "next")
    s1 = snapshot(m4)
    rt = restore(s1)
    legacy = "{\"v\":\"SSH1\",\"kexinit_seen\":true,\"handshake_state\":\"kexinit_exchanged\",\"connected\":true,\"host\":\"host1\",\"host_key_verified\":true,\"known_hosts\":[{\"host\":\"host1\",\"fingerprint\":\"SHA256:fp1\"}],\"display_mode\":\"text\",\"surface\":\"osc133_command_blocks\",\"raw_pty_granted\":false,\"instance_bound\":true,\"command_blocks\":[{\"command\":\"echo hello\",\"exit_status\":0,\"raw_pty_granted\":false}],\"last_error\":\"\",\"last_msg\":\"CONNECTED host1\",\"steps\":7}"
    leg = restore(legacy)
    m2.challenge.score == 100
    and m3.challenge.score == 75
    and m3.challenge.hints_used == 1
    and m3.challenge.round == 2
    and Str.contains(m3.last_msg, "HINT (-25 pts)")
    and m4.challenge.round == 2
    and m4.challenge.lives == 3
    and m4.last_error == "next_available_after_game_over"
    and Str.contains(s1, "\"challenge\"")
    and snapshot(rt) == s1
    and records(rt) == records(m4)
    and view(rt) == view(m4)
    and rt.challenge.score == 75
    and rt.challenge.round == 2
    and !leg.challenge.is_active
    and leg.host == "host1"
    and leg.steps == 7
    and snapshot(leg) == legacy
    and !Str.contains(records(m0), "\"challenge\"")
    and !Str.contains(snapshot(m0), "\"challenge\"")
}

# 11. `next` after game over banks the score into a harder run (level 2:
# 2 lives, 50-pt hints, doubled points, rotated questions so round 1 is
# the host-key question and its correct option has rotated to slot 2);
# `challenge off` returns to viewer (run count persists additively).
expect {
    m0 = init(0)
    m1 = update(m0, 1, "challenge")
    m2 = update(m1, 1, "answer 2")
    m3 = update(m2, 1, "answer 3")
    m4 = update(m3, 1, "answer 1")
    m5 = update(m4, 1, "answer 4")
    m6 = update(m5, 1, "answer 2")
    m7 = update(m6, 1, "answer 3")
    m8 = update(m7, 1, "next")
    m9 = update(m8, 1, "answer 2")
    m10 = update(m9, 1, "challenge off")
    m7.challenge.is_over
    and m8.challenge.is_active
    and !m8.challenge.is_over
    and m8.challenge.level == 2
    and m8.challenge.banked == 975
    and m8.challenge.score == 0
    and m8.challenge.lives == 2
    and m8.challenge.round == 1
    and Str.contains(m8.last_msg, "CHALLENGE NEXT level=2 banked=975")
    and m9.challenge.score == 200
    and Str.contains(stdio_view(m9), "score=1175")
    and !m10.challenge.is_active
    and Str.contains(m10.last_msg, "CHALLENGE OFF")
    and Str.contains(records(m10), "\"runs\"")
}

# 12. Idle guards + exits: answer/hint/next while idle refuse, help and
# idle view advertises the Buttons row, `quit` mid-challenge exits to the
# viewer (session untouched), `quit` while idle keeps BYE behaviour.
expect {
    m0 = init(0)
    a1 = update(m0, 1, "answer 2")
    a2 = update(m0, 1, "hint")
    a3 = update(m0, 1, "next")
    a4 = update(m0, 1, "help")
    c1 = update(m0, 1, "connect host1 SHA256:fp1")
    c2 = update(c1, 1, "challenge")
    c3 = update(c2, 1, "quit")
    q1 = update(m0, 1, "quit")
    a1.last_error == "no_challenge_active"
    and a2.last_error == "no_challenge_active"
    and a3.last_error == "no_challenge_active"
    and Str.contains(a4.last_msg, "challenge")
    and Str.contains(view(m0), "Buttons: [challenge] [help] [status]")
    and c3.connected
    and !c3.challenge.is_active
    and Str.contains(c3.last_msg, "CHALLENGE OFF (quit)")
    and q1.last_msg == "BYE ssh-viewer"
}

# 13. Buttons-row commands work verbatim and case-insensitively; extra
# words are rejected without advancing; a hint at score 0 creates debt
# (never free), a second hint the same round is refused, and earned
# points repay the debt first.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "CHALLENGE")
    bad = update(m1, 1, "answer 2 junk")
    h1 = update(m1, 1, "hint")
    h2 = update(h1, 1, "HINT")
    a1 = update(h1, 1, "Answer 2")
    h3 = update(a1, 1, "hint")
    Str.contains(stdio_view(m1), "Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [hint] [help] [challenge off]")
    and bad.last_error == "extra_args"
    and bad.challenge.round == 1
    and h1.challenge.score == 0
    and h1.challenge.hint_debt == 25
    and challenge_total(h1.challenge) == 0
    and h2.last_error == "hint_already_used"
    and a1.challenge.score == 75
    and a1.challenge.hint_debt == 0
    and a1.challenge.round == 2
    and h3.challenge.score == 50
    and Str.contains(h2.last_msg, "DANGER:")
}

# 14. Seed rotates question and option order (seed 1 starts on the
# host-key question, correct option rotated to slot 2 = b);
# empty/unknown/disconnect-idle input is loud, not
# silent; a forged snapshot is clamped to reachable states.
expect {
    m0 = init(1)
    m1 = update(m0, 1, "challenge")
    a1 = update(m1, 1, "b")
    e1 = update(m0, 1, "")
    u1 = update(m0, 1, "frobnicate")
    d1 = update(m0, 1, "disconnect")
    forged = "{\"v\":\"SSH1\",\"connected\":false,\"host_key_verified\":true,\"raw_pty_granted\":true,\"surface\":\"raw_pty\",\"challenge\":{\"active\":true,\"over\":false,\"won\":true,\"round\":2,\"correct\":6,\"lives\":3,\"streak\":6,\"best_streak\":6,\"score\":999999,\"banked\":999999,\"level\":99,\"hints_used\":99,\"variant\":9,\"hint_debt\":99999}}"
    f1 = restore(forged)
    m1.challenge.variant == 1
    and Str.contains(stdio_view(m1), "host_key_mismatch")
    and a1.challenge.correct == 1
    and a1.challenge.score == 100
    and e1.last_error == "empty_command"
    and u1.last_error == "unknown_command"
    and Str.contains(u1.last_msg, "DANGER:")
    and d1.last_error == "not_connected"
    and !f1.connected
    and !f1.host_key_verified
    and !f1.raw_pty_granted
    and f1.surface == "osc133_command_blocks"
    and f1.challenge.level == 20
    and f1.challenge.score == 19500
    and f1.challenge.banked == 185250
    and f1.challenge.lives == 1
    and f1.challenge.correct == 2
    and !f1.challenge.is_won
    and f1.challenge.variant == 5
    and f1.challenge.hint_debt == 3000
}

# 15. Lose to completion, then `next` rotates question/option order for
# the harder run; `restart` re-runs the same level (setup and viewer
# session preserved, variant advances); connect rejects bad params.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "challenge")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 2")
    n1 = update(m4, 1, "next")
    a1 = update(n1, 1, "answer 2")
    c1 = update(a1, 1, "connect host1 SHA256:fp1")
    r1 = update(c1, 1, "restart")
    p1 = update(m0, 1, "connect host1 SHA256:fp1 bogus=true")
    p2 = update(m0, 1, "connect host1 SHA256:fp1 raw_pty=maybe")
    p3 = update(m0, 1, "connect host1 SHA256:fp1 raw_pty=true raw_pty=false")
    m4.challenge.is_over
    and !m4.challenge.is_won
    and n1.challenge.level == 2
    and n1.challenge.variant == 1
    and a1.challenge.correct == 1
    and a1.challenge.score == 200
    and r1.challenge.level == 2
    and r1.challenge.lives == 2
    and r1.challenge.variant == 2
    and r1.challenge.round == 1
    and r1.challenge.score == 0
    and r1.connected
    and r1.host == "host1"
    and p1.last_error == "invalid_connect_params"
    and p2.last_error == "invalid_connect_params"
    and p3.last_error == "invalid_connect_params"
    and !p1.connected
}

# 16. Hint debt is never forgiven: it survives `challenge off` (and its
# snapshot round-trips), `next` after a debt-laden loss, and `restart`;
# restart preserves level/banked and advances the variant.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "challenge")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "challenge off")
    s3 = snapshot(m3)
    rt3 = restore(s3)
    m4 = update(rt3, 1, "challenge")
    w0 = init(0)
    w1 = update(w0, 1, "challenge")
    w2 = update(w1, 1, "hint")
    w3 = update(w2, 1, "answer 1")
    w4 = update(w3, 1, "answer 1")
    w5 = update(w4, 1, "answer 2")
    w6 = update(w5, 1, "next")
    w7 = update(w6, 1, "answer 2")
    p1 = update(init(0), 1, "challenge")
    p2 = update(p1, 1, "answer 2")
    p3 = update(p2, 1, "answer 3")
    p4 = update(p3, 1, "answer 1")
    p5 = update(p4, 1, "answer 4")
    p6 = update(p5, 1, "answer 2")
    p7 = update(p6, 1, "answer 3")
    p8 = update(p7, 1, "next")
    p9 = update(p8, 1, "restart")
    m2.challenge.hint_debt == 25
    and !m3.challenge.is_active
    and m3.challenge.hint_debt == 25
    and Str.contains(stdio_view(m3), "DANGER: hint_debt=25 carried over")
    and snapshot(rt3) == s3
    and rt3.challenge.hint_debt == 25
    and m4.challenge.variant == 1
    and m4.challenge.hint_debt == 25
    and w5.challenge.is_over
    and !w5.challenge.is_won
    and w6.challenge.level == 2
    and w6.challenge.banked == 0
    and w6.challenge.hint_debt == 25
    and w7.challenge.score == 175
    and w7.challenge.hint_debt == 0
    and p9.challenge.level == 2
    and p9.challenge.banked == 975
    and p9.challenge.lives == 2
    and p9.challenge.variant == 2
    and p9.challenge.score == 0
}

# 17. Button-only win and lose to completion; grade D win (4/6 with a
# hint every round nets 325); spent hint leaves the Buttons row; level
# 20 offers no dead [next]; failed connect changes no session state and
# a refused raw-PTY connect does not pin the host key; hint debt cap.
expect {
    b1 = update(init(0), 1, "challenge")
    b2 = update(b1, 1, "answer 2")
    b3 = update(b2, 1, "answer 3")
    b4 = update(b3, 1, "answer 1")
    b5 = update(b4, 1, "answer 4")
    b6 = update(b5, 1, "answer 2")
    b7 = update(b6, 1, "answer 3")
    b8 = update(b7, 1, "next")
    b9 = update(b8, 1, "challenge off")
    l1 = update(init(0), 1, "challenge")
    l2 = update(l1, 1, "answer 1")
    l3 = update(l2, 1, "answer 1")
    l4 = update(l3, 1, "answer 2")
    d1 = update(init(0), 1, "challenge")
    d2 = update(d1, 1, "hint")
    d3 = update(d2, 1, "answer 1")
    d4 = update(d3, 1, "hint")
    d5 = update(d4, 1, "answer 3")
    d6 = update(d5, 1, "hint")
    d7 = update(d6, 1, "answer 2")
    d8 = update(d7, 1, "hint")
    d9 = update(d8, 1, "answer 4")
    d10 = update(d9, 1, "hint")
    d11 = update(d10, 1, "answer 2")
    d12 = update(d11, 1, "hint")
    d13 = update(d12, 1, "answer 3")
    h1 = update(update(init(0), 1, "challenge"), 1, "hint")
    cap = restore("{\"v\":\"SSH1\",\"challenge\":{\"active\":true,\"round\":1,\"lives\":3,\"level\":1,\"score\":0,\"hint_debt\":150,\"runs\":1}}")
    cap2 = update(cap, 1, "hint")
    top = restore("{\"v\":\"SSH1\",\"challenge\":{\"active\":true,\"over\":true,\"won\":true,\"round\":6,\"correct\":6,\"lives\":1,\"level\":20,\"score\":19500,\"runs\":20}}")
    top2 = update(top, 1, "next")
    c1 = update(init(0), 1, "pin host2 SHA256:fp2")
    c2 = update(c1, 1, "connect host1 SHA256:fp1")
    c3 = update(c2, 1, "connect host2 SHA256:wrong")
    c4 = update(c2, 1, "connect")
    c5 = update(init(0), 1, "connect host3 SHA256:fp3 raw_pty=true grant_pty=false")
    b7.challenge.is_won
    and Str.contains(b7.last_msg, "grade=S")
    and b8.challenge.level == 2
    and !b9.challenge.is_active
    and l4.challenge.is_over
    and !l4.challenge.is_won
    and Str.contains(l4.last_msg, "grade=F")
    and d13.challenge.is_won
    and d13.challenge.correct == 4
    and challenge_net(d13.challenge) == 325
    and Str.contains(d13.last_msg, "grade=D")
    and Str.contains(stdio_view(h1), "Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [help] [challenge off]")
    and !Str.contains(stdio_view(h1), "[hint]")
    and Str.contains(view(top), "Buttons: [challenge] [help] [challenge off]")
    and top2.last_error == "max_level_reached"
    and cap2.last_error == "hint_debt_cap"
    and cap2.challenge.hint_debt == 150
    and c3.connected
    and c3.host == "host1"
    and c3.host_key_verified
    and c3.last_error == "host_key_mismatch"
    and c4.connected
    and c4.host == "host1"
    and List.len(c5.known_hosts) == 0
    and !c5.connected
}
