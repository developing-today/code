import kit.Commands
import kit.Panel
import util.Workspace
import util.WorkspaceCommands
import graph.Graph
import graph.Backup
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

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "example", button_actions(model))

## Every button label is verbatim a typed command that works in this state.
button_actions : Model -> List({ id : Str, action : Str, label : Str })
button_actions = |model| if model.game_status == 1 {
    [
        { id: "guess", action: "guess", label: "guess" },
        { id: "hint", action: "hint", label: "hint" },
        { id: "+", action: "+", label: "+" },
        { id: "-", action: "-", label: "-" },
        { id: "score", action: "score", label: "score" },
        { id: "quit", action: "quit", label: "quit" },
    ]
} else if model.game_status == 2 or model.game_status == 3 {
    [
        { id: "next", action: "next", label: "next" },
        { id: "score", action: "score", label: "score" },
        { id: "help", action: "help", label: "help" },
    ]
} else {
    [
        { id: "play", action: "play", label: "play" },
        { id: "help", action: "help", label: "help" },
    ]
}

buttons_line : Model -> Str
buttons_line = |model| if model.game_status == 1 {
    "Buttons: guess | hint | + | - | up | down | score | quit"
} else if model.game_status == 2 or model.game_status == 3 {
    "Buttons: next | score | help"
} else {
    "Buttons: play | help"
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

## Canonicalise before any dispatch/tape/snapshot: lower-case only the verb
## (symbolic S/T, preset names keep case), tabs become spaces. Length and
## newlines are preserved so dispatch_rows limits still apply.
canonical_raw : Str -> Str
canonical_raw = |raw| {
    folded = List.fold(Str.to_utf8(raw), { out: [], sep: Bool.False, started: Bool.False }, |acc, b|
        if b == 9 {
            { out: List.append(acc.out, 32), sep: acc.started, started: acc.started }
        } else if b == 32 or b == 10 or b == 13 {
            { out: List.append(acc.out, b), sep: acc.started, started: acc.started }
        } else if !acc.sep and b >= 65 and b <= 90 {
            { out: List.append(acc.out, b + 32), sep: Bool.False, started: Bool.True }
        } else {
            { out: List.append(acc.out, b), sep: acc.sep, started: Bool.True }
        })
    Str.from_utf8_lossy(folded.out)
}

## Setup-preserving reset: calculator, workspace, hint debt and campaign
## difficulty survive; only the live campaign score/progress clears, so a
## hint can never be refunded by resetting.
reset_model : Model -> Model
reset_model = |model| { ..model, extra_lines: [], game_campaign: if model.game_status == 2 or model.game_status == 3 { model.game_campaign + 1 } else { model.game_campaign }, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "Reset. Calculator setup, workspace and any hint debt are kept. Type play for the challenge. ${help}" }

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, canonical_raw(raw), 200, "Convert with mode, symbolic, umask, delta or table, or type play for the challenge. ${help} ${workspace_help}", { reset: |_seed| reset_model(model), example, apply: dispatch })

## is_umask distinguishes a plain mode reading from a umask application;
## show_table renders the permission breakdown table; last_cmd tracks the
## canonical validated command for workspace history and snapshots.
Model : {
    value : U64,
    requested : U64,
    mask : U64,
    is_umask : Bool,
    show_special : Bool,
    show_table : Bool,
    has_value : Bool,
    last_cmd : Str,
    extra_lines : List(Str),
    workspace : Workspace.State,
    rev : U64,
    message : Str,
    ok : Bool,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_status : U64,
    game_hints : U64,
    game_streak : U64,
    game_pick : U64,
    game_debt : U64,
    game_campaign : U64,
}

title = "chmod and umask Helper"
app_id = "chmod-bitmask"
help = "Enter a mode to convert. Try mode 751, mode 4751, delta 644 +w, or umask 022 666. Or type play for the 8-round challenge: guess <n> or a bare number, + / - moves the pick (up/down = 10), hint (max 2 a round, 15 points, debt if score is short), score, next, again, quit."
workspace_help = "Workspace: presets, preset save|load|del <name>, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."


init : U64 -> Model
init = |_seed| {
    value: 0,
    requested: 0,
    mask: 0,
    is_umask: Bool.False,
    show_special: Bool.False,
    show_table: Bool.False,
    has_value: Bool.False,
    last_cmd: "",
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    rev: 0,
    message: help,
    ok: Bool.True,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_status: 0,
    game_hints: 0,
    game_streak: 0,
    game_pick: 1,
    game_debt: 0,
    game_campaign: 0,
}

example : Model -> Model
example = |model| if model.game_status == 1 { paused(model) } else { apply(model, ["mode", "751"]) }

extra_notice : Model, Str -> Model
extra_notice = |model, verb| { ..model, ok: Bool.False, message: "Extra words after ${verb} - nothing changed. Type ${verb} on its own, or help." }

dispatch : Model, List(Str) -> Model
dispatch = |model, words| {
    verb = Commands.arg(words, 0)
    single = List.len(words) == 1
    if List.is_empty(words) {
        { ..model, ok: Bool.False, message: "Empty command - nothing changed. Type help, or play for the challenge." }
    } else if verb == "reset" or verb == "example" {
        # Single reset/example are intercepted by dispatch_rows; reaching
        # here means extra words, which must never wipe or run anything.
        extra_notice(model, verb)
    } else {
        match verb {
            "export" => if model.game_status == 1 { paused(model) } else { WorkspaceCommands.export(model, words, app_id) }
            "history" => if model.game_status == 1 { paused(model) } else { WorkspaceCommands.history(model, words) }
            "presets" => if model.game_status == 1 { paused(model) } else { WorkspaceCommands.presets(model, words) }
            "preset" => if model.game_status == 1 { paused(model) } else { WorkspaceCommands.preset(model, words, current_cmd(model), current_summary(model), apply_ws) }
            "pin" => if model.game_status == 1 { paused(model) } else { WorkspaceCommands.pin(model, words, current_cmd(model), current_summary(model)) }
            "compare" => if model.game_status == 1 { paused(model) } else { WorkspaceCommands.compare(model, words) }
            "undo" => if model.game_status == 1 { paused(model) } else { WorkspaceCommands.undo(model, words, apply_ws) }
            "redo" => if model.game_status == 1 { paused(model) } else { WorkspaceCommands.redo(model, words, apply_ws) }
            "play" => challenge_start_cmd(model, words)
            "challenge" => challenge_start_cmd(model, words)
            "start" => challenge_start_cmd(model, words)
            "again" => if single { challenge_next_cmd(model) } else { extra_notice(model, verb) }
            "restart" => if single { challenge_restart(model) } else { extra_notice(model, verb) }
            "next" => if single { challenge_next_cmd(model) } else { extra_notice(model, verb) }
            "skip" => if single { challenge_skip(model) } else { extra_notice(model, verb) }
            "guess" => challenge_guess_cmd(model, words)
            "answer" => challenge_guess_cmd(model, words)
            "enter" => if single { challenge_guess(model, model.game_pick) } else { extra_notice(model, verb) }
            "go" => if single { challenge_guess(model, model.game_pick) } else { extra_notice(model, verb) }
            "hint" => if single { challenge_hint_cmd(model) } else { extra_notice(model, verb) }
            "clue" => if single { challenge_hint_cmd(model) } else { extra_notice(model, verb) }
            "score" => if single { { ..model, ok: Bool.True, message: challenge_score_text(model) } } else { extra_notice(model, verb) }
            "quit" => if single { challenge_quit(model) } else { extra_notice(model, verb) }
            "stop" => if single { challenge_quit(model) } else { extra_notice(model, verb) }
            "+" => if single { challenge_adjust(model, 1, Bool.True) } else { extra_notice(model, verb) }
            "more" => if single { challenge_adjust(model, 1, Bool.True) } else { extra_notice(model, verb) }
            "up" => if single { challenge_adjust(model, 10, Bool.True) } else { extra_notice(model, verb) }
            "-" => if single { challenge_adjust(model, 1, Bool.False) } else { extra_notice(model, verb) }
            "less" => if single { challenge_adjust(model, 1, Bool.False) } else { extra_notice(model, verb) }
            "down" => if single { challenge_adjust(model, 10, Bool.False) } else { extra_notice(model, verb) }
            "help" => if single { challenge_help(model) } else { extra_notice(model, verb) }
            _ => if model.game_status == 1 {
                if single {
                    match parse_decimal(verb) {
                        Ok(n) => challenge_guess(model, n)
                        Err(_) => { ..model, ok: Bool.False, message: "\"${verb}\" is not a round command - nothing changed. Guess a number, or type hint, score, or quit. The calculator is paused mid-round." }
                    }
                } else {
                    { ..model, ok: Bool.False, message: "Not a round command - nothing changed. Guess with guess <n>, or type hint, score, or quit. The calculator is paused mid-round." }
                }
            } else {
                apply(model, words)
            }
        }
    }
}

current_cmd : Model -> Str
current_cmd = |model| if model.has_value { model.last_cmd } else { "" }

current_summary : Model -> Str
current_summary = |model| {
    if !model.has_value {
        ""
    } else if model.is_umask {
        "umask ${octal_text(model.mask)} ${octal_text(model.requested)} -> ${octal_text(model.value)}"
    } else {
        "${octal_for(model.value, model.show_special)} (${symbolic_text(model.value)})"
    }
}

## Parse 3 or 4 octal digits into a 9-bit or 12-bit mode.
parse_octal_flex : Str -> Try({ val : U64, four : Bool }, Str)
parse_octal_flex = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if (len != 3 and len != 4) or !List.all(bytes, |b| b >= 48 and b <= 55) {
        Err("BAD")
    } else {
        Ok({ val: List.fold(bytes, 0, |acc, b| acc * 8 + (b - 48).to_u64()), four: len == 4 })
    }
}

## Parse exactly three octal digits into a 9-bit mode.
parse_octal : Str -> Try(U64, Str)
parse_octal = |text| match parse_octal_flex(text) {
    Ok(r) if !r.four => Ok(r.val)
    _ => Err("BAD")
}

## Parse the nine-character symbolic form including special bits s/S/t/T.
parse_symbolic : Str -> Try({ val : U64, special : Bool }, Str)
parse_symbolic = |text| {
    bytes = Str.to_utf8(text)
    letters = [114, 119, 120, 114, 119, 120, 114, 119, 120]
    if List.len(bytes) != 9 {
        Err("BAD")
    } else {
        List.fold_with_index(bytes, Ok({ val: 0, special: Bool.False }), |acc, b, i| match acc {
            Err(_) => Err("BAD")
            Ok(st) => {
                letter = List.get(letters, i) ?? 0
                if b == letter {
                    Ok({ ..st, val: st.val + bit(8 - i) })
                } else if b == 45 {
                    Ok(st)
                } else if i == 2 and b == 115 {
                    # Owner 's': setuid (2048) + owner exec (64).
                    Ok({ val: U64.bitwise_or(st.val, 2112), special: Bool.True })
                } else if i == 2 and b == 83 {
                    # Owner 'S': setuid (2048) without exec.
                    Ok({ val: U64.bitwise_or(st.val, 2048), special: Bool.True })
                } else if i == 5 and b == 115 {
                    # Group 's': setgid (1024) + group exec (8).
                    Ok({ val: U64.bitwise_or(st.val, 1032), special: Bool.True })
                } else if i == 5 and b == 83 {
                    # Group 'S': setgid (1024) without exec.
                    Ok({ val: U64.bitwise_or(st.val, 1024), special: Bool.True })
                } else if i == 8 and b == 116 {
                    # Other 't': sticky (512) + other exec (1).
                    Ok({ val: U64.bitwise_or(st.val, 513), special: Bool.True })
                } else if i == 8 and b == 84 {
                    # Other 'T': sticky (512) without exec.
                    Ok({ val: U64.bitwise_or(st.val, 512), special: Bool.True })
                } else {
                    Err("BAD")
                }
            }
        })
    }
}

## Apply one or more comma-separated symbolic chmod clauses (e.g. "+x,g-w,o=r")
## to a 12-bit integer mode.
apply_delta_expr : U64, Str -> Try(U64, Str)
apply_delta_expr = |start, expr| {
    clauses = Str.split_on(expr, ",")
    if List.is_empty(clauses) or List.any(clauses, |c| c == "") {
        Err("BAD")
    } else {
        List.fold(clauses, Ok(start), |acc, clause| match acc {
            Err(_) => Err("BAD")
            Ok(cur) => apply_clause(cur, clause)
        })
    }
}

apply_clause : U64, Str -> Try(U64, Str)
apply_clause = |mode, clause| {
    bytes = Str.to_utf8(clause)
    split = split_who_op(bytes)
    if split.op == 0 or List.is_empty(split.perms) {
        Err("BAD")
    } else {
        who_mask = if List.is_empty(split.who) {
            # Empty who defaults to 'a' (all 9 rwx bits).
            511
        } else {
            List.fold(split.who, Ok(0), |acc, b| match acc {
                Err(_) => Err("BAD")
                Ok(m) => match b {
                    117 => Ok(U64.bitwise_or(m, 448)) # u: 0700
                    103 => Ok(U64.bitwise_or(m, 56)) # g: 0070
                    111 => Ok(U64.bitwise_or(m, 7)) # o: 0007
                    97 => Ok(U64.bitwise_or(m, 511)) # a: 0777
                    _ => Err("BAD")
                }
            }) ?? 4096
        }
        if who_mask == 4096 {
            Err("BAD")
        } else {
            has_u = U64.bitwise_and(who_mask, 448) > 0
            has_g = U64.bitwise_and(who_mask, 56) > 0
            has_o = U64.bitwise_and(who_mask, 7) > 0
            explicit_who = !List.is_empty(split.who)
            perm_res = List.fold(split.perms, Ok(0), |acc, b| match acc {
                Err(_) => Err("BAD")
                Ok(bits) => match b {
                    114 => Ok(U64.bitwise_or(bits, U64.bitwise_and(who_mask, 292))) # r: 0444
                    119 => Ok(U64.bitwise_or(bits, U64.bitwise_and(who_mask, 146))) # w: 0222
                    120 => Ok(U64.bitwise_or(bits, U64.bitwise_and(who_mask, 73))) # x: 0111
                    115 => {
                        sb = (if has_u { 2048 } else { 0 }) + (if has_g { 1024 } else { 0 })
                        if sb == 0 { Err("BAD") } else { Ok(U64.bitwise_or(bits, sb)) }
                    }
                    116 => {
                        if has_o or !explicit_who { Ok(U64.bitwise_or(bits, 512)) } else { Err("BAD") }
                    }
                    _ => Err("BAD")
                }
            })
            match perm_res {
                Err(_) => Err("BAD")
                Ok(bits) => match split.op {
                    43 => Ok(U64.bitwise_or(mode, bits)) # +
                    45 => Ok(U64.bitwise_and(mode, U64.bitwise_xor(bits, 4095))) # -
                    61 => {
                        special_clear = (if has_u { 2048 } else { 0 }) + (if has_g { 1024 } else { 0 }) + (if has_o { 512 } else { 0 })
                        clear_mask = U64.bitwise_or(who_mask, special_clear)
                        Ok(U64.bitwise_or(U64.bitwise_and(mode, U64.bitwise_xor(clear_mask, 4095)), bits))
                    }
                    _ => Err("BAD")
                }
            }
        }
    }
}

split_who_op : List(U8) -> { who : List(U8), op : U8, perms : List(U8) }
split_who_op = |bytes|
    List.fold(bytes, { who: [], op: 0, perms: [] }, |acc, b|
        if acc.op != 0 {
            { ..acc, perms: List.append(acc.perms, b) }
        } else if b == 43 or b == 45 or b == 61 {
            { ..acc, op: b }
        } else {
            { ..acc, who: List.append(acc.who, b) }
        })

bit : U64 -> U64
bit = |n| if n == 0 { 1 } else { 2 * bit(n - 1) }

## Render a 9-bit mode as three octal digits, e.g. 488 -> "750".
octal_text : U64 -> Str
octal_text = |v| Str.from_utf8_lossy([
    (48 + ((v / 64) % 8)).to_u8_wrap(),
    (48 + ((v / 8) % 8)).to_u8_wrap(),
    (48 + (v % 8)).to_u8_wrap(),
])

octal_for : U64, Bool -> Str
octal_for = |v, show_special| {
    sp = (v / 512) % 8
    if show_special or sp > 0 {
        "${Str.from_utf8_lossy([(48 + sp).to_u8_wrap()])}${octal_text(v)}"
    } else {
        octal_text(v)
    }
}

## Render a 12-bit mode in symbolic form, e.g. 488 -> "rwxr-x---", 2541 -> "rwsr-xr-x".
symbolic_text : U64 -> Str
symbolic_text = |v| {
    letters = [114, 119, 120, 114, 119, 120, 114, 119, 120]
    bytes = List.map_with_index(letters, |letter, i| {
        set = U64.bitwise_and(v, bit(8 - i)) > 0
        if i == 2 and U64.bitwise_and(v, 2048) > 0 {
            if set { 115 } else { 83 } # s / S
        } else if i == 5 and U64.bitwise_and(v, 1024) > 0 {
            if set { 115 } else { 83 } # s / S
        } else if i == 8 and U64.bitwise_and(v, 512) > 0 {
            if set { 116 } else { 84 } # t / T
        } else if set {
            letter
        } else {
            45
        }
    })
    Str.from_utf8_lossy(bytes)
}

special_text : U64 -> Str
special_text = |v| {
    flags = List.join([
        if U64.bitwise_and(v, 2048) > 0 { ["setuid"] } else { [] },
        if U64.bitwise_and(v, 1024) > 0 { ["setgid"] } else { [] },
        if U64.bitwise_and(v, 512) > 0 { ["sticky"] } else { [] },
    ])
    sp = (v / 512) % 8
    if List.is_empty(flags) { "none (0)" } else { "${Str.join_with(flags, ", ")} (${sp.to_str()})" }
}

binary3 : U64 -> Str
binary3 = |d| Str.from_utf8_lossy([
    if U64.bitwise_and(d, 4) > 0 { 49 } else { 48 },
    if U64.bitwise_and(d, 2) > 0 { 49 } else { 48 },
    if U64.bitwise_and(d, 1) > 0 { 49 } else { 48 },
])

## One permission class ("Owner", "Group" or "Other") as "rwx (7)".
class_text : U64, U64 -> Str
class_text = |v, shift| {
    digit = (v / bit(shift)) % 8
    letters = if digit == 0 {
        "---"
    } else {
        part = List.map_with_index([114, 119, 120], |letter, i| if U64.bitwise_and(digit, bit(2 - i)) > 0 { letter } else { 45 })
        Str.from_utf8_lossy(part)
    }
    "${letters} (${digit.to_str()})"
}

parse_calc : List(Str) -> Try({ value : U64, requested : U64, mask : U64, is_umask : Bool, show_special : Bool, show_table : Bool, last_cmd : Str, message : Str }, Str)
parse_calc = |words| match Commands.arg(words, 0) {
    "mode" => {
        if List.len(words) != 2 {
            Err("Try mode 751 or mode 4751 to read an octal mode.")
        } else {
            match parse_octal_flex(Commands.arg(words, 1)) {
                Ok(r) => {
                    show_special = r.four or r.val >= 512
                    oct = octal_for(r.val, show_special)
                    sym = symbolic_text(r.val)
                    Ok({ value: r.val, requested: 0, mask: 0, is_umask: Bool.False, show_special, show_table: Bool.False, last_cmd: "mode ${oct}", message: "Mode ${oct} is ${sym}." })
                }
                Err(_) => Err("Enter three or four octal digits (0-7), e.g. mode 751 or mode 4751.")
            }
        }
    }
    "symbolic" => {
        if List.len(words) != 2 {
            Err("Try symbolic rwxr-x--x or symbolic rwsr-x--x.")
        } else {
            match parse_symbolic(Commands.arg(words, 1)) {
                Ok(r) => {
                    oct = octal_for(r.val, r.special)
                    sym = symbolic_text(r.val)
                    Ok({ value: r.val, requested: 0, mask: 0, is_umask: Bool.False, show_special: r.special, show_table: Bool.False, last_cmd: "mode ${oct}", message: "Mode ${sym} is ${oct}." })
                }
                Err(_) => Err("Enter nine characters: r, w, x, s, S, t, T or - in valid positions, e.g. symbolic rwxr-x--x.")
            }
        }
    }
    "umask" => {
        if List.len(words) != 3 {
            Err("Try umask 022 666 to apply mask 022 to a requested 666.")
        } else {
            match parse_octal(Commands.arg(words, 1)) {
                Err(_) => Err("Enter the mask as three octal digits, e.g. umask 022 666.")
                Ok(mask) => match parse_octal(Commands.arg(words, 2)) {
                    Err(_) => Err("Enter the requested mode as three octal digits, e.g. umask 022 666.")
                    Ok(requested) => {
                        v = U64.bitwise_and(requested, U64.bitwise_xor(mask, 511))
                        Ok({ value: v, requested, mask, is_umask: Bool.True, show_special: Bool.False, show_table: Bool.False, last_cmd: "umask ${octal_text(mask)} ${octal_text(requested)}", message: "umask ${octal_text(mask)} turns ${octal_text(requested)} into ${octal_text(v)}." })
                    }
                }
            }
        }
    }
    "delta" => {
        if List.len(words) != 3 {
            Err("Try delta 644 +w, delta 775 g-w, or delta 644 u+w,o=r.")
        } else {
            match parse_octal_flex(Commands.arg(words, 1)) {
                Err(_) => Err("Enter the starting mode as three or four octal digits, e.g. delta 644 +w.")
                Ok(base) => match apply_delta_expr(base.val, Commands.arg(words, 2)) {
                    Err(_) => Err("Use symbolic clauses like +w, g-w, o=r, u+s, or o-t separated by commas.")
                    Ok(v) => {
                        show_special = base.four or v >= 512
                        oct = octal_for(v, show_special)
                        sym = symbolic_text(v)
                        cmd = "delta ${octal_for(base.val, base.four)} ${Commands.arg(words, 2)}"
                        Ok({ value: v, requested: base.val, mask: 0, is_umask: Bool.False, show_special, show_table: Bool.False, last_cmd: cmd, message: "${octal_for(base.val, base.four)} ${Commands.arg(words, 2)} -> ${oct} (${sym})." })
                    }
                }
            }
        }
    }
    "table" => {
        if List.len(words) != 2 {
            Err("Try table 751 or table 4751 to view the permission breakdown table.")
        } else {
            match parse_octal_flex(Commands.arg(words, 1)) {
                Err(_) => Err("Enter three or four octal digits, e.g. table 751.")
                Ok(r) => {
                    show_special = r.four or r.val >= 512
                    oct = octal_for(r.val, show_special)
                    sym = symbolic_text(r.val)
                    Ok({ value: r.val, requested: 0, mask: 0, is_umask: Bool.False, show_special, show_table: Bool.True, last_cmd: "table ${oct}", message: "Table for mode ${oct} (${sym})." })
                }
            }
        }
    }
    _ => Err("Unknown command - nothing changed. Try mode 751, mode 4751, symbolic rwxr-x--x, umask 022 666, delta 644 +w, table 751, or play.")
}

apply : Model, List(Str) -> Model
apply = |model, words| match parse_calc(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(res) => {
        summary = if res.is_umask {
            "umask ${octal_text(res.mask)} ${octal_text(res.requested)} -> ${octal_text(res.value)}"
        } else {
            "${octal_for(res.value, res.show_special)} (${symbolic_text(res.value)})"
        }
        workspace = Workspace.finish_calculation(model.workspace, res.last_cmd, { input: res.last_cmd, summary })
        {
            value: res.value,
            requested: res.requested,
            mask: res.mask,
            is_umask: res.is_umask,
            show_special: res.show_special,
            show_table: res.show_table,
            has_value: Bool.True,
            last_cmd: res.last_cmd,
            extra_lines: [],
            workspace,
            rev: model.rev + 1,
            ok: Bool.True,
            message: res.message,
            game_level: model.game_level,
            game_score: model.game_score,
            game_lives: model.game_lives,
            game_tries: model.game_tries,
            game_status: model.game_status,
            game_hints: model.game_hints,
            game_streak: model.game_streak,
            game_pick: model.game_pick,
            game_debt: model.game_debt,
            game_campaign: model.game_campaign,
        }
    }
}

## Workspace loads (undo/redo/preset) must not refund hint debt or wipe a
## finished campaign; they are blocked mid-round, so carry game state over.
apply_ws : Model, Workspace.State, Str -> Model
apply_ws = |model, workspace, msg| {
    loaded = load_from_command(workspace.active.input, workspace, msg, Bool.False)
    { ..loaded, game_level: model.game_level, game_score: model.game_score, game_lives: model.game_lives, game_tries: model.game_tries, game_status: model.game_status, game_hints: model.game_hints, game_streak: model.game_streak, game_pick: model.game_pick, game_debt: model.game_debt, game_campaign: model.game_campaign }
}

lines : Model -> List(Str)
lines = |model| {
    base = if model.game_status == 1 {
        challenge_lines(model)
    } else if model.game_status == 2 or model.game_status == 3 {
        List.concat(challenge_lines(model), calc_lines(model))
    } else {
        List.concat(challenge_lines(model), calc_lines(model))
    }
    List.append(base, buttons_line(model))
}

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if !List.is_empty(model.extra_lines) {
        model.extra_lines
    } else if !model.has_value {
        []
    } else if model.show_table {
        sp = (model.value / 512) % 8
        u = (model.value / 64) % 8
        g = (model.value / 8) % 8
        o = model.value % 8
        [
            "Class   | Sym | Oct | Bin | Bits",
            "Special | --- |  ${sp.to_str()}  | ${binary3(sp)} | ${special_text(model.value)}",
            "Owner   | ${class_text(model.value, 6)} | ${binary3(u)} | read=${bit_yn(u, 4)} write=${bit_yn(u, 2)} exec=${bit_yn(u, 1)}",
            "Group   | ${class_text(model.value, 3)} | ${binary3(g)} | read=${bit_yn(g, 4)} write=${bit_yn(g, 2)} exec=${bit_yn(g, 1)}",
            "Other   | ${class_text(model.value, 0)} | ${binary3(o)} | read=${bit_yn(o, 4)} write=${bit_yn(o, 2)} exec=${bit_yn(o, 1)}",
        ]
    } else if model.is_umask {
        [
            "Requested: ${octal_text(model.requested)}",
            "Umask: ${octal_text(model.mask)}",
            "Result: ${octal_text(model.value)}",
            "Symbolic: ${symbolic_text(model.value)}",
        ]
    } else {
        base = [
            "Octal: ${octal_for(model.value, model.show_special)}",
            "Symbolic: ${symbolic_text(model.value)}",
            "Owner: ${class_text(model.value, 6)}",
            "Group: ${class_text(model.value, 3)}",
            "Other: ${class_text(model.value, 0)}",
        ]
        if model.show_special or model.value >= 512 {
            List.append(base, "Special: ${special_text(model.value)}")
        } else {
            base
        }
    }
}

bit_yn : U64, U64 -> Str
bit_yn = |d, mask| if U64.bitwise_and(d, mask) > 0 { "y" } else { "n" }

## Arcade challenge (game-quality pass, mirroring lane TY): eight fixed
## escalating rounds over this calculator's own domain. Guess the exact
## whole-number answer: tries a round (fewer on rematches), three lives a
## campaign, capped hints cost 15 at once (debt if score is short, never
## refunded), streaks raise the award, grades S-F on finish. Status: 0
## idle, 1 playing, 2 won, 3 lost. The calculator (and workspace) pauses
## while a round is live; quit leaves. Verbs canonicalise (case/whitespace)
## before dispatch; legacy aliases challenge/start/answer/restart/skip work;
## an optional numeric seed after challenge/play/start is accepted for
## compatibility but the campaign itself is fixed.
challenge_prompt : U64 -> Str
challenge_prompt = |level| if level == 1 { "What octal mode is rwxr-x---? Answer with 3 octal digits as a number." } else if level == 2 { "What octal mode is rw-r-----? Answer with 3 octal digits as a number." } else if level == 3 { "What is the decimal value of mode 755?" } else if level == 4 { "umask 022 applied to requested 777 gives what octal mode?" } else if level == 5 { "What octal mode is rwsr-xr-x? Answer with 4 octal digits as a number." } else if level == 6 { "What is the decimal value of mode 4755?" } else if level == 7 { "delta 777 o-wx,g-w gives what octal mode?" } else if level == 8 { "A file requested 777 under umask 077, then everyone gains execute (delta +x): final octal mode?" } else { "No round." }

challenge_answer : U64 -> U64
challenge_answer = |level| if level == 1 { 750 } else if level == 2 { 640 } else if level == 3 { 493 } else if level == 4 { 755 } else if level == 5 { 4755 } else if level == 6 { 2541 } else if level == 7 { 754 } else if level == 8 { 711 } else { 0 }

challenge_hint : U64 -> Str
challenge_hint = |level| if level == 1 { "Each class digit is r=4 + w=2 + x=1; do owner, group, other in order." } else if level == 2 { "Add r=4, w=2, x=1 within each class; one class has nothing at all." } else if level == 3 { "Octal place values: hundreds digit times 64, tens times 8, plus units." } else if level == 4 { "A mask bit removes that permission from the requested mode." } else if level == 5 { "Owner s means the setuid special digit plus owner execute." } else if level == 6 { "The special digit is worth 512 each; add the decimal value of the rest." } else if level == 7 { "Apply each clause to only the class it names, subtracting w=2 and x=1 where removed." } else if level == 8 { "First the mask strips whole classes, then the delta sets execute bits for everyone." } else { "No hint." }

## Rematches escalate: campaign 2 allows 2 tries a round, campaign 3+ only 1.
tries_for : U64 -> U64
tries_for = |campaign| if campaign >= 3 { 1 } else if campaign == 2 { 2 } else { 3 }

grade_text : Model -> Str
grade_text = |m| {
    net = if m.game_score > m.game_debt { m.game_score - m.game_debt } else { 0 }
    if m.game_status == 2 {
        if net >= 1900 { "S" } else if net >= 1600 { "A" } else if net >= 1200 { "B" } else if net >= 800 { "C" } else { "D" }
    } else if net >= 800 {
        "D"
    } else {
        "F"
    }
}

challenge_score_text : Model -> Str
challenge_score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Debt: ${m.game_debt.to_str()}  Round: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Pick: ${m.game_pick.to_str()}  Campaign: ${m.game_campaign.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Grade: ${grade_text(m)}  Final score: ${m.game_score.to_str()}  Debt: ${m.game_debt.to_str()}. Type next for a harder rematch."
} else if m.game_status == 3 {
    "GAME OVER. Grade: ${grade_text(m)}  Final score: ${m.game_score.to_str()}  Debt: ${m.game_debt.to_str()}. Type next for a harder rematch."
} else {
    "No game running. Type play to start the 8-round challenge."
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 0 {
    ["GOAL: clear all 8 rounds before your 3 lives run out. Type play to start; the calculator pauses mid-round."]
} else if m.game_status == 1 {
    danger = if m.game_lives == 1 or m.game_tries == 1 { ["DANGER: last ${if m.game_lives == 1 { "life" } else { "try" }} - a wrong guess costs ${if m.game_tries == 1 { "a life" } else { "a try" }}!"] } else { [] }
    debt_line = if m.game_debt > 0 { ["Hint debt: ${m.game_debt.to_str()} - awards repay it first; reset/quit/restart do not clear it."] } else { [] }
    List.concat(List.concat(["GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(m.game_level)}", challenge_score_text(m), "Guess with guess <n> or a bare number; + / - moves the pick (up/down = 10), guess commits it."], danger), debt_line)
} else {
    [challenge_score_text(m)]
}

paused : Model -> Model
paused = |model| { ..model, ok: Bool.False, message: "The calculator is paused during round ${model.game_level.to_str()}/8 - guess, hint, or quit first." }

## Starting after a finish is an escalating rematch (fewer tries, richer
## awards); starting from idle/quit keeps the current campaign difficulty.
## Hint debt always carries over.
challenge_start : Model -> Model
challenge_start = |m| {
    campaign = if m.game_status == 2 or m.game_status == 3 { m.game_campaign + 1 } else if m.game_campaign == 0 { 1 } else { m.game_campaign }
    { ..m, extra_lines: [], rev: m.rev + 1, game_level: 1, game_score: 0, game_lives: 3, game_tries: tries_for(campaign), game_status: 1, game_hints: 0, game_streak: 0, game_pick: 1, game_campaign: campaign, ok: Bool.True, message: "Campaign ${campaign.to_str()} (${tries_for(campaign).to_str()} tries a round). Round 1/8: ${challenge_prompt(1)} Guess the exact whole number." }
}

challenge_restart : Model -> Model
challenge_restart = |m| if m.game_status == 2 or m.game_status == 3 {
    challenge_start(m)
} else if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-round challenge." }
} else {
    campaign = if m.game_campaign == 0 { 1 } else { m.game_campaign }
    { ..m, extra_lines: [], rev: m.rev + 1, game_level: 1, game_score: 0, game_lives: 3, game_tries: tries_for(campaign), game_status: 1, game_hints: 0, game_streak: 0, game_pick: 1, game_campaign: campaign, ok: Bool.True, message: "Restarted campaign ${campaign.to_str()} - score reset, hint debt kept. Round 1/8: ${challenge_prompt(1)}" }
}

## Parse a whole decimal number (at most nine digits); leading zeros are
## fine, so leading zeros do not change the guessed number.
parse_decimal : Str -> Try(U64, Str)
parse_decimal = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 9 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err("BAD")
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    }
}

challenge_start_cmd : Model, List(Str) -> Model
challenge_start_cmd = |model, words|
    if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit." }
    } else if List.len(words) == 1 {
        challenge_start(model)
    } else if List.len(words) == 2 {
        match parse_decimal(Commands.arg(words, 1)) {
            Ok(_) => challenge_start(model)
            Err(_) => { ..model, ok: Bool.False, message: "Try play or challenge 42 - the optional seed is a whole number; the campaign itself is fixed." }
        }
    } else {
        { ..model, ok: Bool.False, message: "Try play or challenge 42 - the optional seed is a whole number; the campaign itself is fixed." }
    }

challenge_next_cmd : Model -> Model
challenge_next_cmd = |model|
    if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. Next restarts after a win or loss." }
    } else {
        challenge_start(model)
    }

challenge_help : Model -> Model
challenge_help = |model| {
    ..model,
    ok: Bool.True,
    extra_lines: if model.game_status == 1 {
        model.extra_lines
    } else {
        [
            "Challenge: play starts 8 rounds, 3 tries a round, 3 lives a campaign.",
            "guess <n> or a bare number answers exactly; + / - moves the pick (up/down = 10) and guess commits it; hint costs 15 at once (max 2 a round, debt if score is short, never refunded); streaks raise the award.",
            "next or again starts a harder rematch after a win or loss (fewer tries), restart starts over at once, skip costs a life, quit leaves. The calculator pauses mid-round.",
        ]
    },
    message: help,
}

challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-round challenge." }
} else {
    { ..m, extra_lines: [], rev: m.rev + 1, game_campaign: if m.game_status == 2 or m.game_status == 3 { m.game_campaign + 1 } else { m.game_campaign }, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "Left the challenge at round ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator." }
}

challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else if m.game_hints >= 2 {
    { ..m, ok: Bool.False, message: "Hint cap reached for this round (2) - no charge. Guess, or skip for a life." }
} else {
    paid = if m.game_score >= 15 { 15 } else { m.game_score }
    { ..m, extra_lines: [], rev: m.rev + 1, game_hints: m.game_hints + 1, game_score: m.game_score - paid, game_debt: m.game_debt + (15 - paid), ok: Bool.True, message: "Hint (-15${if paid < 15 { ", shortfall added to debt" } else { "" }}): ${challenge_hint(m.game_level)}" }
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else {
    pick = if up { m.game_pick + step } else if m.game_pick > step { m.game_pick - step } else { 1 }
    { ..m, extra_lines: [], rev: m.rev + 1, game_pick: pick, ok: Bool.True, message: "Pick: ${pick.to_str()}. Type guess to commit it, or + / - to move it." }
}

challenge_guess_cmd : Model, List(Str) -> Model
challenge_guess_cmd = |model, words|
    if List.len(words) == 1 {
        challenge_guess(model, model.game_pick)
    } else if List.len(words) == 2 {
        match parse_decimal(Commands.arg(words, 1)) {
            Ok(n) => challenge_guess(model, n)
            Err(_) => { ..model, ok: Bool.False, message: "Try guess <n> with a whole number. That costs no try." }
        }
    } else {
        { ..model, ok: Bool.False, message: "Try guess <n> with a whole number. That costs no try." }
    }

challenge_guess : Model, U64 -> Model
challenge_guess = |m, guess| {
    if m.game_status != 1 {
        { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge, then guess <n>." }
    } else if guess == challenge_answer(m.game_level) {
        award = 60 + 20 * m.game_tries + 10 * m.game_level + 25 * m.game_streak + 25 * (if m.game_campaign > 1 { m.game_campaign - 1 } else { 0 })
        repaid = if award > m.game_debt { m.game_debt } else { award }
        paid = award - repaid
        score = m.game_score + paid
        debt = m.game_debt - repaid
        if m.game_level >= 8 {
            won = { ..m, extra_lines: [], rev: m.rev + 1, game_score: score, game_debt: debt, game_status: 2, game_streak: m.game_streak + 1, ok: Bool.True }
            { ..won, message: "Correct! +${paid.to_str()} points. YOU WIN! Grade: ${grade_text(won)}  Final score: ${score.to_str()}. Type next for a harder rematch." }
        } else {
            next_level = m.game_level + 1
            { ..m, extra_lines: [], rev: m.rev + 1, game_level: next_level, game_score: score, game_debt: debt, game_tries: tries_for(m.game_campaign), game_hints: 0, game_streak: m.game_streak + 1, game_pick: 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points${if repaid > 0 { " (${repaid.to_str()} repaid hint debt)" } else { "" }}. Round ${next_level.to_str()}/8: ${challenge_prompt(next_level)}" }
        }
    } else {
        answer = challenge_answer(m.game_level)
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        if m.game_tries > 1 {
            tries = m.game_tries - 1
            { ..m, extra_lines: [], rev: m.rev + 1, game_tries: tries, game_pick: guess, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction}. ${tries.to_str()} tries left this round." }
        } else if m.game_lives > 1 {
            lives = m.game_lives - 1
            { ..m, extra_lines: [], rev: m.rev + 1, game_lives: lives, game_tries: tries_for(m.game_campaign), game_streak: 0, game_pick: 1, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction} - round failed, the answer was ${answer.to_str()}. ${lives.to_str()} lives left; same round again: ${challenge_prompt(m.game_level)}" }
        } else {
            lost = { ..m, extra_lines: [], rev: m.rev + 1, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, ok: Bool.True }
            { ..lost, message: "${near}${guess.to_str()} is ${direction} - the answer was ${answer.to_str()}. GAME OVER. Grade: ${grade_text(lost)}  Final score: ${m.game_score.to_str()}. Type next for a harder rematch." }
        }
    }
}

## Legacy skip: give up the round for a life and move on (or lose).
challenge_skip : Model -> Model
challenge_skip = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else {
    lives = if m.game_lives > 0 { m.game_lives - 1 } else { 0 }
    feedback = "Skipped round ${m.game_level.to_str()}. The answer was ${challenge_answer(m.game_level).to_str()} (-1 life)."
    if lives == 0 or m.game_level >= 8 {
        lost = { ..m, extra_lines: [], rev: m.rev + 1, game_lives: lives, game_tries: 0, game_status: 3, game_streak: 0, ok: Bool.True }
        { ..lost, message: "${feedback} GAME OVER. Grade: ${grade_text(lost)}  Final score: ${m.game_score.to_str()}. Type next for a harder rematch." }
    } else {
        next_level = m.game_level + 1
        { ..m, extra_lines: [], rev: m.rev + 1, game_level: next_level, game_lives: lives, game_tries: tries_for(m.game_campaign), game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "${feedback} Round ${next_level.to_str()}/8: ${challenge_prompt(next_level)}" }
    }
}

challenge_suffix : Model -> Str
challenge_suffix = |m| if m.game_status == 0 { "" } else {
    "\n; game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_status.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_pick.to_str()} ${m.game_debt.to_str()} ${m.game_campaign.to_str()}"
}

## Apply a validated "; game ..." snapshot suffix to a restored model.
## New snapshots carry 10 fields (debt, campaign appended); legacy 8-field
## snapshots restore with campaign 1 and their unpaid hints converted to
## debt. Reachable-state bounds reject forged scores/lives/tries/streaks;
## anything out of range leaves the model idle, as legacy snapshots do.
challenge_apply_suffix : Model, List(Str) -> Model
challenge_apply_suffix = |m, words| {
    level = parse_decimal(Commands.arg(words, 0)) ?? 99
    score = parse_decimal(Commands.arg(words, 1)) ?? 999999
    lives = parse_decimal(Commands.arg(words, 2)) ?? 99
    tries = parse_decimal(Commands.arg(words, 3)) ?? 99
    status = parse_decimal(Commands.arg(words, 4)) ?? 99
    hints = parse_decimal(Commands.arg(words, 5)) ?? 99
    streak = parse_decimal(Commands.arg(words, 6)) ?? 99
    pick = parse_decimal(Commands.arg(words, 7)) ?? 0
    legacy = List.len(words) == 8
    debt = if legacy { 15 * hints } else { parse_decimal(Commands.arg(words, 8)) ?? 999999 }
    campaign = if legacy { 1 } else { parse_decimal(Commands.arg(words, 9)) ?? 99 }
    max_round = 60 + 20 * tries_for(campaign) + 80 + 175 + 25 * (if campaign > 1 { campaign - 1 } else { 0 })
    done = if status == 2 { 8 } else { if level > 0 { level - 1 } else { 0 } }
    shape_ok = (status == 1 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= tries_for(campaign))
        or (status == 2 and level == 8 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= tries_for(campaign) and streak >= 1)
        or (status == 3 and lives == 0 and tries == 0)
    if (legacy or List.len(words) == 10) and level >= 1 and level <= 8 and score <= max_round * done and debt <= 100000 and status >= 1 and status <= 3 and hints <= 99 and (legacy or hints <= 2) and streak <= 8 and pick >= 1 and pick <= 1000000 and campaign >= 1 and campaign <= 99 and shape_ok {
        applied = { ..m, game_level: level, game_score: score, game_lives: lives, game_tries: tries, game_status: status, game_hints: hints, game_streak: streak, game_pick: pick, game_debt: debt, game_campaign: campaign, ok: Bool.True }
        { ..applied, message: challenge_score_text(applied) }
    } else {
        m
    }
}

challenge_play : Model, List(Str) -> Model
challenge_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))

records : Model -> Str
records = |model| {
    snap = snapshot(model)
    presets = List.map(Workspace.list_presets(model.workspace), |p| { name: p.name, command: p.input })
    pinned = Workspace.has_comparison(model.workspace)
    hint = if pinned { "pin" } else { "local" }
    gp = Graph.workspace_proposal({ app_id, snapshot: snap, persistence_hint: hint, rev: model.rev, pinned, presets })
    backup_json = Backup.manifest_json(app_id, "${app_id}-rev-${model.rev.to_str()}", [
        Backup.artifact("instances/${app_id}/graph-proposal.json", "application/json", gp),
        Backup.artifact("instances/${app_id}/workspace.txt", "text/plain", snap),
    ])
    line_json = "[${Str.join_with(List.map(lines(model), RocJson.quote), ",")}]"
    Str.join_with([
        "{\"app_id\":${RocJson.quote(app_id)}",
        "\"message\":${RocJson.quote(model.message)}",
        "\"ok\":${if model.ok { "true" } else { "false" }}",
        "\"lines\":${line_json}",
        "\"workspace_schema\":\"id.workspace/v1\"",
        "\"persistence_hint\":${RocJson.quote(hint)}",
        "\"rev\":${model.rev.to_str()}",
        "\"game\":${RocJson.quote(challenge_suffix(model))}",
        "\"graph_proposal\":${RocJson.quote(gp)}",
        "\"backup_manifest\":${backup_json}}",
    ], ",")
}

## Snapshot workspace state via Workspace.encode_lines (`ws1`), keeping
## empty pristine state as "", with the challenge state appended as a
## "; game ..." suffix line when a campaign is live or finished. The
## suffix is stripped before decoding, so legacy snapshots (no suffix)
## restore idle and the ws1 payload is unchanged.
snapshot : Model -> Str
snapshot = |model| {
    base = if !model.has_value and Workspace.is_pristine(model.workspace) {
        ""
    } else {
        Workspace.encode_lines(model.last_cmd, model.workspace)
    }
    "${base}${challenge_suffix(model)}"
}

load_from_command : Str, Workspace.State, Str, Bool -> Model
load_from_command = |cmd, workspace, msg, use_calc_msg| {
    rev = if workspace.next_seq > 0 { workspace.next_seq - 1 } else { 0 }
    if cmd == "" {
        { ..init(0), workspace, rev, message: msg, ok: Bool.True }
    } else {
        match parse_calc(Str.split_on(cmd, " ")) {
            Err(_) => { ..init(0), workspace, rev, message: msg, ok: Bool.True }
            Ok(res) => {
                value: res.value,
                requested: res.requested,
                mask: res.mask,
                is_umask: res.is_umask,
                show_special: res.show_special,
                show_table: res.show_table,
                has_value: Bool.True,
                last_cmd: res.last_cmd,
                extra_lines: [],
                workspace,
                rev,
                ok: Bool.True,
                message: if use_calc_msg { res.message } else { msg },
                game_level: 0,
                game_score: 0,
                game_lives: 3,
                game_tries: 3,
                game_status: 0,
                game_hints: 0,
                game_streak: 0,
                game_pick: 1,
                game_debt: 0,
                game_campaign: 0,
            }
        }
    }
}

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, "\n; game ")
    base = restore_base(Commands.arg(parts, 0))
    if List.len(parts) == 2 {
        challenge_apply_suffix(base, Str.split_on(Commands.arg(parts, 1), " "))
    } else {
        base
    }
}

restore_base : Str -> Model
restore_base = |text| {
    if Str.starts_with(text, "ws1\n") {
        match Workspace.decode_lines(text, Workspace.initial(Workspace.default_history_cap)) {
            Err(_) => init(0)
            Ok(decoded) => load_from_command(decoded.command, decoded.state, help, Bool.True)
        }
    } else if Str.starts_with(text, "mode ") or Str.starts_with(text, "umask ") or Str.starts_with(text, "symbolic ") or Str.starts_with(text, "delta ") or Str.starts_with(text, "table ") {
        apply(init(0), Str.split_on(Str.trim(text), " "))
    } else {
        init(0)
    }
}

## Oracles: existing worked examples preserved verbatim, plus special bits,
## symbolic delta apply, permission table, workspace commands, and id-graph.
expect lines(example(init(0))) == [
    "GOAL: clear all 8 rounds before your 3 lives run out. Type play to start; the calculator pauses mid-round.",
    "Octal: 751",
    "Symbolic: rwxr-x--x",
    "Owner: rwx (7)",
    "Group: r-x (5)",
    "Other: --x (1)",
    "Buttons: play | help",
]
expect lines(update(init(0), 1, "symbolic rwxr-x---")) == [
    "GOAL: clear all 8 rounds before your 3 lives run out. Type play to start; the calculator pauses mid-round.",
    "Octal: 750",
    "Symbolic: rwxr-x---",
    "Owner: rwx (7)",
    "Group: r-x (5)",
    "Other: --- (0)",
    "Buttons: play | help",
]
expect lines(update(init(0), 1, "umask 022 666")) == [
    "GOAL: clear all 8 rounds before your 3 lives run out. Type play to start; the calculator pauses mid-round.",
    "Requested: 666",
    "Umask: 022",
    "Result: 644",
    "Symbolic: rw-r--r--",
    "Buttons: play | help",
]
expect lines(update(init(0), 1, "umask 022 777")) == [
    "GOAL: clear all 8 rounds before your 3 lives run out. Type play to start; the calculator pauses mid-round.",
    "Requested: 777",
    "Umask: 022",
    "Result: 755",
    "Symbolic: rwxr-xr-x",
    "Buttons: play | help",
]
expect lines(update(init(0), 1, "mode 000")) == [
    "GOAL: clear all 8 rounds before your 3 lives run out. Type play to start; the calculator pauses mid-round.",
    "Octal: 000",
    "Symbolic: ---------",
    "Owner: --- (0)",
    "Group: --- (0)",
    "Other: --- (0)",
    "Buttons: play | help",
]
expect !update(init(0), 1, "mode 888").ok
expect !update(init(0), 1, "mode 75").ok
expect !update(init(0), 1, "symbolic rwxr-x--y").ok
expect !update(init(0), 1, "symbolic rwxr-x--").ok
expect !update(init(0), 1, "umask 022 888").ok
expect update(example(init(0)), 1, "mode 888").value == 489
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "umask 022 666"))) == update(init(0), 1, "umask 022 666")
expect restore(snapshot(update(init(0), 1, "symbolic rwxr-x---"))).value == 488
expect Str.contains(records(example(init(0))), "rwxr-x--x")
expect Str.contains(view(example(init(0))), "chmod and umask Helper")
expect Str.contains(stdio_view(update(init(0), 1, "umask 022 777")), "Result: 755")

# Special bits: setuid, setgid, sticky (4-digit octal and s/S/t/T symbolic).
expect {
    m4755 = update(init(0), 1, "mode 4755")
    m1777 = update(init(0), 1, "mode 1777")
    m2755 = update(init(0), 1, "mode 2755")
    m4644 = update(init(0), 1, "symbolic rwSr--r--")
    symbolic_text(m4755.value) == "rwsr-xr-x"
        and symbolic_text(m1777.value) == "rwxrwxrwt"
        and symbolic_text(m2755.value) == "rwxr-sr-x"
        and m4644.value == 2468
        and List.any(lines(m4755), |l| l == "Special: setuid (4)")
}

# Symbolic delta apply: +x, g-w, o=r, comma-separated, and special bits.
expect {
    d1 = update(init(0), 1, "delta 644 +x")
    d2 = update(init(0), 1, "delta 775 g-w")
    d3 = update(init(0), 1, "delta 644 o=r")
    d4 = update(init(0), 1, "delta 755 u+s,g-x,o=r")
    d5 = update(init(0), 1, "delta 1777 o-t")
    octal_for(d1.value, d1.show_special) == "755"
        and octal_for(d2.value, d2.show_special) == "755"
        and octal_for(d3.value, d3.show_special) == "644"
        and octal_for(d4.value, d4.show_special) == "4744"
        and octal_for(d5.value, d5.show_special) == "0777"
        and octal_text(d5.value) == "777"
        and !update(init(0), 1, "delta 644 z+x").ok
}

# Permission breakdown table & workspace commands (preset, pin, compare, undo, redo, export).
expect {
    m0 = update(init(0), 1, "mode 750")
    m1 = update(m0, 1, "preset save app")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "umask 022 666")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    undone = update(m4, 1, "undo")
    redone = update(undone, 1, "redo")
    tbl = update(init(0), 1, "table 4755")
    exp = update(m4, 1, "export graph")
    rec = records(m4)
    Str.contains(cmp.message, "Comparing")
        and List.any(cmp.extra_lines, |l| l == "Comparison: Different inputs")
        and undone.value == 488
        and redone.value == 420
        and List.any(lines(tbl), |l| Str.contains(l, "Special |"))
        and exp.ok
        and Str.contains(rec, "\"id.backup/v2\"")
        and Str.contains(rec, "\"workspace_schema\":\"id.workspace/v1\"")
        and restore(snapshot(m4)).value == m4.value
        and restore(snapshot(m4)).workspace == m4.workspace
        and restore(snapshot(m4)).rev == m4.rev
        and !List.any(Str.to_utf8(stdio_view(tbl)), |b| b == 27)
}

# Challenge: GOAL view, live HUD, and verbatim Buttons row.
expect {
    c1 = update(init(0), 1, "play")
    c1.game_status == 1
        and c1.game_level == 1
        and c1.game_lives == 3
        and c1.game_tries == 3
        and Str.contains(view(c1), "GOAL round 1/8")
        and Str.contains(view(c1), "Score: 0")
        and Str.contains(view(c1), "Lives: 3")
        and Str.contains(view(c1), "Tries: 3")
        and Str.contains(view(c1), "Buttons: guess | hint | + | - | up | down | score | quit")
        and Str.contains(stdio_view(c1), "Buttons: guess | hint | + | - | up | down | score | quit")
        and Str.contains(stdio_view(c1), "GOAL round 1/8")
}

# Challenge: a full winning campaign (streak bonus included), then next
# restarts. Perfect awards: 130+165+200+235+270+305+340+375 = 2020.
expect {
    won = challenge_play(init(0), ["play", "guess 750", "guess 640", "guess 493", "guess 755", "guess 4755", "guess 2541", "guess 754", "guess 711"])
    again = update(won, 1, "next")
    won.game_status == 2
        and won.game_score == 2020
        and won.game_streak == 8
        and won.game_lives == 3
        and Str.contains(view(won), "YOU WIN!")
        and Str.contains(view(won), "Grade: S")
        and Str.contains(view(won), "Buttons: next | score | help")
        and Str.contains(challenge_score_text(won), "YOU WIN")
        and again.game_status == 1
        and again.game_level == 1
        and again.game_score == 0
        and again.game_campaign == 2
        and again.game_tries == 2
        and restore(snapshot(won)).game_status == 2
        and restore(snapshot(won)).game_score == 2020
}

# Challenge: three wrong guesses fail the round for a life and retry it;
# nine lose the campaign, and again restarts after the loss.
expect {
    failed = challenge_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"])
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    retry = update(lost, 1, "again")
    failed.game_lives == 2
        and failed.game_tries == 3
        and failed.game_level == 1
        and failed.game_streak == 0
        and lost.game_status == 3
        and lost.game_lives == 0
        and lost.game_tries == 0
        and Str.contains(view(lost), "GAME OVER")
        and Str.contains(view(lost), "Grade: F")
        and retry.game_status == 1
        and retry.game_level == 1
        and retry.game_lives == 3
        and retry.game_campaign == 2
        and retry.game_tries == 2
}

# Challenge: hint shaves the award, quit leaves, challenge state round-trips
# through snapshots (snapshot-string equality; the message is not stored),
# and legacy snapshots restore idle.
expect {
    hinted = challenge_play(init(0), ["play", "hint", "guess 750"])
    mid = challenge_play(init(0), ["play", "guess 750", "hint"])
    restored = restore(snapshot(mid))
    with_calc = challenge_play(init(0), ["mode 750", "play", "guess 750"])
    hinted.game_hints == 0
        and hinted.game_score == 115
        and mid.game_hints == 1
        and mid.game_score == 115
        and snapshot(restored) == snapshot(mid)
        and restored.game_status == 1
        and restored.game_level == 2
        and restored.game_score == 115
        and restored.game_hints == 1
        and Str.contains(snapshot(with_calc), "; game 2 130")
        and restore(snapshot(with_calc)).value == 488
        and restore(snapshot(with_calc)).game_level == 2
        and snapshot(restore(snapshot(with_calc))) == snapshot(with_calc)
        and update(mid, 1, "quit").game_status == 0
        and restore("mode 750").value == 488
        and restore("mode 750").game_status == 0
        and restore("symbolic rwxr-x---").game_status == 0
        and restore("") == init(0)
        and restore(snapshot(example(init(0)))) == example(init(0))
}

# Challenge: +/- pick with up/down, guess commits the pick, bare numbers
# answer, too-low/too-high plus close feedback, DANGER on the last try,
# and the calculator paused mid-round.
expect {
    s0 = update(init(0), 1, "play")
    p1 = update(s0, 1, "+")
    p2 = update(p1, 1, "up")
    p3 = update(p2, 1, "-")
    p4 = update(p3, 1, "down")
    w1 = update(p4, 1, "guess")
    w2 = update(w1, 1, "700")
    paused_calc = update(w2, 1, "mode 750")
    high = update(s0, 1, "guess 800")
    a1 = update(w2, 1, "guess 750")
    p1.game_pick == 2
        and p2.game_pick == 12
        and p3.game_pick == 11
        and p4.game_pick == 1
        and w1.game_tries == 2
        and Str.contains(w1.message, "too low")
        and w2.game_tries == 1
        and Str.contains(w2.message, "Close!")
        and Str.contains(w2.message, "too low")
        and Str.contains(view(w2), "DANGER: last try")
        and !paused_calc.ok
        and paused_calc.value == 0
        and paused_calc.game_status == 1
        and Str.contains(paused_calc.message, "paused")
        and Str.contains(high.message, "too high")
        and a1.game_score == 90
        and a1.game_level == 2
        and a1.game_streak == 1
}

# Challenge aliases and guards; calculator and workspace work again after quit.
expect {
    s0 = update(init(0), 1, "challenge 42")
    answered = update(s0, 1, "answer 750")
    skipped = update(answered, 1, "skip")
    restarted = update(skipped, 1, "restart")
    bad_format = update(restarted, 1, "guess xyz")
    next_mid = update(restarted, 1, "next")
    scored = update(restarted, 1, "score")
    helped = update(init(0), 1, "help")
    helped_cap = update(init(0), 1, "Help")
    quit_then_calc = challenge_play(init(0), ["play", "quit", "mode 750"])
    s0.game_status == 1
        and s0.game_level == 1
        and answered.game_level == 2
        and answered.game_score == 130
        and skipped.game_level == 3
        and skipped.game_lives == 2
        and restarted.game_level == 1
        and restarted.game_lives == 3
        and restarted.game_score == 0
        and !bad_format.ok
        and bad_format.game_tries == 3
        and !next_mid.ok
        and next_mid.game_level == 1
        and next_mid.game_status == 1
        and Str.contains(scored.message, "Score: 0")
        and Str.contains(helped.message, "play")
        and helped_cap.ok and Str.contains(helped_cap.message, "play")
        and quit_then_calc.value == 488
        and quit_then_calc.game_status == 0
        and !update(init(0), 1, "guess 750").ok
        and !update(init(0), 1, "hint").ok
        and !update(init(0), 1, "quit").ok
}

# Canonicalisation, verbatim buttons in every state, and invalid/extra-word
# input that explains itself without wiping state.
expect {
    idle = init(0)
    s0 = update(idle, 1, "  PlAy\t")
    guessed = update(s0, 1, "  GUESS   750 ")
    sym = update(idle, 1, "SYMBOLIC rwSr--r--")
    calc = update(idle, 1, "MODE 751")
    reset_junk = update(calc, 1, "reset junk")
    example_junk = update(calc, 1, "example junk")
    hint_junk = update(s0, 1, "hint junk")
    quit_junk = update(s0, 1, "quit junk")
    unknown = update(s0, 1, "xyzzy")
    empty = update(s0, 1, "   ")
    Str.contains(view(idle), "Buttons: play | help")
        and s0.game_status == 1
        and guessed.game_level == 2
        and guessed.game_score == 130
        and sym.value == 2468
        and calc.value == 489
        and !reset_junk.ok and reset_junk.value == 489
        and !example_junk.ok and example_junk.value == 489
        and !hint_junk.ok and hint_junk.game_hints == 0 and hint_junk.game_debt == 0
        and !quit_junk.ok and quit_junk.game_status == 1
        and !unknown.ok and unknown.game_tries == 3 and Str.contains(unknown.message, "not a round command")
        and !empty.ok and empty.game_status == 1
        and update(s0, 1, "guess").game_tries == 2
        and update(s0, 1, "hint").game_hints == 1
        and update(s0, 1, "+").game_pick == 2
        and update(s0, 1, "-").game_pick == 1
        and update(s0, 1, "up").game_pick == 11
        and update(s0, 1, "down").game_pick == 1
        and update(s0, 1, "score").ok
        and update(s0, 1, "quit").game_status == 0
}

# Hints are capped at 2 a round and cost 15 at once, as debt when the score
# cannot cover it; restart/reset/quit never refund the debt, awards repay it.
expect {
    capped = challenge_play(init(0), ["play", "hint", "hint"])
    third = update(capped, 1, "hint")
    repaid = update(capped, 1, "guess 750")
    restarted = challenge_play(init(0), ["play", "hint", "restart"])
    reset = update(challenge_play(init(0), ["play", "hint"]), 1, "reset")
    quit_debt = challenge_play(init(0), ["play", "hint", "quit", "play", "guess 750"])
    capped.game_hints == 2
        and capped.game_score == 0
        and capped.game_debt == 30
        and !third.ok and third.game_hints == 2 and third.game_debt == 30
        and repaid.game_score == 100 and repaid.game_debt == 0
        and restarted.game_debt == 15 and restarted.game_score == 0 and restarted.game_level == 1
        and reset.game_status == 0 and reset.game_debt == 15
        and quit_debt.game_score == 115 and quit_debt.game_debt == 0
}

# Reset preserves calculator setup; idle snapshot stays byte-identical;
# legacy 8-field snapshots restore (unpaid hints become debt) and forged
# unreachable states are rejected to idle.
expect {
    calc = update(init(0), 1, "mode 751")
    reset = update(calc, 1, "reset")
    legacy = restore("mode 751\n; game 2 130 3 3 1 1 1 1")
    forged_score = restore("mode 751\n; game 8 99999 3 3 2 0 8 1 0 1")
    forged_lives = restore("mode 751\n; game 1 0 0 3 1 0 0 1 0 1")
    forged_hints = restore("mode 751\n; game 1 0 3 3 1 9 0 1 0 1")
    reset.value == 489
        and reset.game_status == 0
        and restore(snapshot(reset)).value == 489
        and snapshot(init(0)) == ""
        and snapshot(update(init(0), 1, "reset")) == ""
        and legacy.game_status == 1 and legacy.game_level == 2
        and legacy.game_debt == 15 and legacy.game_campaign == 1
        and forged_score.game_status == 0
        and forged_lives.game_status == 0
        and forged_hints.game_status == 0
}

# Escalating rematch: campaign 2 gives 2 tries but richer awards, and a
# hinted perfect campaign still grades below a clean one.
expect {
    won = challenge_play(init(0), ["play", "guess 750", "guess 640", "guess 493", "guess 755", "guess 4755", "guess 2541", "guess 754", "guess 711"])
    rematch = challenge_play(won, ["next", "guess 750"])
    hinted_win = challenge_play(init(0), ["play", "hint", "hint", "guess 750", "guess 640", "guess 493", "guess 755", "guess 4755", "guess 2541", "guess 754", "guess 711"])
    rematch.game_campaign == 2
        and rematch.game_level == 2
        and rematch.game_score == 135
        and rematch.game_tries == 2
        and hinted_win.game_status == 2
        and hinted_win.game_score == 1990
        and grade_text(hinted_win) == "S"
        and grade_text(won) == "S"
}
