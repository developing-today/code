import kit.Commands
import kit.Panel
import util.Workspace
import util.WorkspaceCommands
import graph.Graph
import graph.Backup
import lib.RocJson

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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| "${Panel.with_help(panel(model), "Try an example")}\n[Challenge] [Hint] [Next] [Help]"

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n[Challenge] [Hint] [Next] [Help]"

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 200, "Convert with mode, symbolic, umask, delta or table, or play challenge. ${help} ${workspace_help}", { reset: init, example, apply: dispatch })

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
    game_active : Bool,
    game_over : Bool,
    game_won : Bool,
    game_seed : U64,
    game_round : U64,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_streak : U64,
    game_kind : U64,
    game_target : U64,
    game_aux : U64,
    game_prompt : Str,
    game_answer : Str,
    game_feedback : Str,
    game_answered : Bool,
    game_hint_used : Bool,
}

title = "chmod and umask Helper"
app_id = "chmod-bitmask"
help = "Enter a mode to convert. Try mode 750, mode 4755, delta 644 +x, or umask 022 666. Or type challenge [seed] for the arcade quiz: answer <value> (alias guess), hint (-25 pts), next, restart."
workspace_help = "Workspace: presets, preset save|load|del <name>, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

game_rounds : U64
game_rounds = 8
game_goal : U64
game_goal = 500
game_hint_cost : U64
game_hint_cost = 25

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
    game_active: Bool.False,
    game_over: Bool.False,
    game_won: Bool.False,
    game_seed: 0,
    game_round: 0,
    game_level: 0,
    game_score: 0,
    game_lives: 0,
    game_streak: 0,
    game_kind: 0,
    game_target: 0,
    game_aux: 0,
    game_prompt: "",
    game_answer: "",
    game_feedback: "",
    game_answered: Bool.False,
    game_hint_used: Bool.False,
}

example : Model -> Model
example = |model| apply(model, ["mode", "750"])

dispatch : Model, List(Str) -> Model
dispatch = |model, words| match Commands.arg(words, 0) {
    "export" => WorkspaceCommands.export(model, words, app_id)
    "history" => WorkspaceCommands.history(model, words)
    "presets" => WorkspaceCommands.presets(model, words)
    "preset" => WorkspaceCommands.preset(model, words, current_cmd(model), current_summary(model), apply_ws)
    "pin" => WorkspaceCommands.pin(model, words, current_cmd(model), current_summary(model))
    "compare" => WorkspaceCommands.compare(model, words)
    "undo" => WorkspaceCommands.undo(model, words, apply_ws)
    "redo" => WorkspaceCommands.redo(model, words, apply_ws)
    "challenge" => challenge_cmd(model, words)
    "Challenge" => challenge_cmd(model, words)
    "play" => challenge_cmd(model, words)
    "start" => challenge_cmd(model, words)
    "restart" => restart_cmd(model)
    "Restart" => restart_cmd(model)
    "answer" => answer_game(model, words)
    "Answer" => answer_game(model, words)
    "guess" => answer_game(model, words)
    "Guess" => answer_game(model, words)
    "hint" => hint_game(model)
    "Hint" => hint_game(model)
    "next" => next_game(model)
    "Next" => next_game(model)
    "skip" => next_game(model)
    "help" => challenge_help(model)
    "Help" => challenge_help(model)
    _ => apply(model, words)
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
            Err("Try mode 750 or mode 4755 to read an octal mode.")
        } else {
            match parse_octal_flex(Commands.arg(words, 1)) {
                Ok(r) => {
                    show_special = r.four or r.val >= 512
                    oct = octal_for(r.val, show_special)
                    sym = symbolic_text(r.val)
                    Ok({ value: r.val, requested: 0, mask: 0, is_umask: Bool.False, show_special, show_table: Bool.False, last_cmd: "mode ${oct}", message: "Mode ${oct} is ${sym}." })
                }
                Err(_) => Err("Enter three or four octal digits (0-7), e.g. mode 750 or mode 4755.")
            }
        }
    }
    "symbolic" => {
        if List.len(words) != 2 {
            Err("Try symbolic rwxr-x--- or symbolic rwsr-xr-x.")
        } else {
            match parse_symbolic(Commands.arg(words, 1)) {
                Ok(r) => {
                    oct = octal_for(r.val, r.special)
                    sym = symbolic_text(r.val)
                    Ok({ value: r.val, requested: 0, mask: 0, is_umask: Bool.False, show_special: r.special, show_table: Bool.False, last_cmd: "mode ${oct}", message: "Mode ${sym} is ${oct}." })
                }
                Err(_) => Err("Enter nine characters: r, w, x, s, S, t, T or - in valid positions, e.g. symbolic rwxr-x---.")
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
            Err("Try delta 644 +x, delta 755 g-w, or delta 644 u+x,o=r.")
        } else {
            match parse_octal_flex(Commands.arg(words, 1)) {
                Err(_) => Err("Enter the starting mode as three or four octal digits, e.g. delta 644 +x.")
                Ok(base) => match apply_delta_expr(base.val, Commands.arg(words, 2)) {
                    Err(_) => Err("Use symbolic clauses like +x, g-w, o=r, u+s, or o-t separated by commas.")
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
            Err("Try table 750 or table 4755 to view the permission breakdown table.")
        } else {
            match parse_octal_flex(Commands.arg(words, 1)) {
                Err(_) => Err("Enter three or four octal digits, e.g. table 750.")
                Ok(r) => {
                    show_special = r.four or r.val >= 512
                    oct = octal_for(r.val, show_special)
                    sym = symbolic_text(r.val)
                    Ok({ value: r.val, requested: 0, mask: 0, is_umask: Bool.False, show_special, show_table: Bool.True, last_cmd: "table ${oct}", message: "Table for mode ${oct} (${sym})." })
                }
            }
        }
    }
    _ => Err("Try mode 750, mode 4755, symbolic rwxr-x---, umask 022 666, delta 644 +x, or table 750.")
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
            game_active: model.game_active and !model.game_over,
            game_over: model.game_over,
            game_won: model.game_won,
            game_seed: model.game_seed,
            game_round: model.game_round,
            game_level: model.game_level,
            game_score: model.game_score,
            game_lives: model.game_lives,
            game_streak: model.game_streak,
            game_kind: model.game_kind,
            game_target: model.game_target,
            game_aux: model.game_aux,
            game_prompt: model.game_prompt,
            game_answer: model.game_answer,
            game_feedback: model.game_feedback,
            game_answered: model.game_answered,
            game_hint_used: model.game_hint_used,
        }
    }
}

apply_ws : Model, Workspace.State, Str -> Model
apply_ws = |_model, workspace, msg| load_from_command(workspace.active.input, workspace, msg, Bool.False)

lines : Model -> List(Str)
lines = |model| {
    if model.game_active {
        [
            "CHALLENGE Round ${model.game_round.to_str()}/${game_rounds.to_str()} - Level: ${model.game_level.to_str()}",
            "Score: ${model.game_score.to_str()} / Goal: ${game_goal.to_str()}  Streak: ${model.game_streak.to_str()}  Lives: ${model.game_lives.to_str()}",
            danger_line(model),
            model.game_prompt,
            model.game_feedback,
            if model.game_over {
                if model.game_won { "YOU WIN! Type restart or next to play again." } else { "GAME OVER. Type restart or next to try again." }
            } else {
                "Commands: answer <value> (alias guess), hint (-${game_hint_cost.to_str()} pts), next, help"
            },
        ]
    } else if !List.is_empty(model.extra_lines) {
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

## Arcade challenge: 8 seeded rounds, 3 lives, goal 500. Rounds escalate
## symbolic<->octal (level 1), umask (2), special bits (3), then delta and
## a mixed final round (4). Correct answers reuse the conversion helpers
## above (symbolic_text, octal_for, apply_delta_expr, umask AND-NOT), so
## quiz answers can never disagree with the converter. Aliases guess/skip/
## play/start and the capitalised button words canonicalise onto the same
## handlers in dispatch; there is no command tape in this app to update.
GameQuestion : { kind : U64, target : U64, aux : U64, prompt : Str, answer : Str, level : U64 }

rng_next : U64 -> U64
rng_next = |x| (x * 1103515245 + 12345) % 2147483648

plain_mode : U64, U64, U64 -> U64
plain_mode = |h1, h2, h3| (4 + h1 % 4) * 64 + (h2 % 8) * 8 + h3 % 8

umask_question : Str, U64, U64, U64, U64 -> GameQuestion
umask_question = |prefix, level, h1, h2, h3| {
    mask = (h1 % 8) * 64 + (h2 % 8) * 8 + h3 % 8
    requested = if h2 % 2 == 0 { 438 } else { 511 }
    result = U64.bitwise_and(requested, U64.bitwise_xor(mask, 511))
    { kind: 2, target: result, aux: mask, level, answer: octal_text(result), prompt: "${prefix}umask ${octal_text(mask)} applied to requested ${octal_text(requested)} gives what octal mode? Answer with 3 octal digits." }
}

special_question : Str, U64, U64, U64, U64, U64 -> GameQuestion
special_question = |prefix, level, kind, h1, h2, h3| {
    sp = List.get([4, 2, 1, 5, 3], h1 % 5) ?? 4
    val = sp * 512 + plain_mode(h1, h2, h3)
    if kind == 3 {
        { kind, target: val, aux: val, level, answer: symbolic_text(val), prompt: "${prefix}What symbolic mode is ${octal_for(val, Bool.True)}? Answer with 9 characters, using s/S/t/T for special bits." }
    } else {
        { kind, target: val, aux: val, level, answer: octal_for(val, Bool.True), prompt: "${prefix}What octal mode is ${symbolic_text(val)}? Answer with 4 octal digits." }
    }
}

delta_question : Str, U64, U64, U64, U64 -> GameQuestion
delta_question = |prefix, level, h1, h2, h3| {
    base = plain_mode(h1, h2, h3)
    clause = List.get(["+x", "g-w", "o=r", "u+x", "a+r", "g+w", "o-x", "u+s"], h2 % 8) ?? "+x"
    result = match apply_delta_expr(base, clause) {
        Ok(v) => v
        Err(_) => base
    }
    { kind: 5, target: result, aux: base, level, answer: octal_for(result, result >= 512), prompt: "${prefix}delta ${octal_text(base)} ${clause} gives what octal mode? Answer with octal digits (4 if special bits result)." }
}

make_question : U64, U64 -> GameQuestion
make_question = |seed, round| {
    level = (round + 1) / 2
    prefix = "Round ${round.to_str()}/${game_rounds.to_str()} - Level ${level.to_str()}: "
    h1 = rng_next(seed % 2147483647 + round * 7919)
    h2 = rng_next(h1)
    h3 = rng_next(h2)
    val = plain_mode(h1, h2, h3)
    if round == 1 {
        { kind: 0, target: val, aux: val, level, answer: octal_text(val), prompt: "${prefix}What octal mode is ${symbolic_text(val)}? Answer with 3 octal digits." }
    } else if round == 2 {
        { kind: 1, target: val, aux: val, level, answer: symbolic_text(val), prompt: "${prefix}What symbolic mode is ${octal_text(val)}? Answer with 9 characters (r, w, x or -)." }
    } else if round == 3 or round == 4 {
        umask_question(prefix, level, h1, h2, h3)
    } else if round == 5 {
        special_question(prefix, level, 3, h1, h2, h3)
    } else if round == 6 {
        special_question(prefix, level, 4, h1, h2, h3)
    } else if round == 7 {
        delta_question(prefix, level, h1, h2, h3)
    } else if h1 % 3 == 0 {
        umask_question(prefix, level, h1, h2, h3)
    } else if h1 % 3 == 1 {
        special_question(prefix, level, 4, h1, h2, h3)
    } else {
        delta_question(prefix, level, h1, h2, h3)
    }
}

danger_line : Model -> Str
danger_line = |model|
    if model.game_lives <= 1 {
        "DANGER: last life - one more miss ends the run!"
    } else if model.game_lives == 2 {
        "Danger: 2 lives left - misses cost a life."
    } else {
        "Danger: low - ${model.game_lives.to_str()} lives left."
    }

start_game : Model, U64 -> Model
start_game = |model, seed| {
    q = make_question(seed, 1)
    {
        ..model,
        extra_lines: [],
        rev: model.rev + 1,
        ok: Bool.True,
        message: "Challenge started (seed ${seed.to_str()}): ${q.prompt} Reach ${game_goal.to_str()} pts in ${game_rounds.to_str()} rounds with 3 lives.",
        game_active: Bool.True,
        game_over: Bool.False,
        game_won: Bool.False,
        game_seed: seed,
        game_round: 1,
        game_level: q.level,
        game_score: 0,
        game_lives: 3,
        game_streak: 0,
        game_kind: q.kind,
        game_target: q.target,
        game_aux: q.aux,
        game_prompt: q.prompt,
        game_answer: q.answer,
        game_feedback: "Answer with: answer <value> (alias guess). Hint costs ${game_hint_cost.to_str()} pts; next skips for a life.",
        game_answered: Bool.False,
        game_hint_used: Bool.False,
    }
}

parse_seed : Str -> Try(U64, Str)
parse_seed = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 9 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err("BAD")
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words|
    if List.len(words) == 1 {
        start_game(model, if model.game_seed == 0 { 42 } else { model.game_seed + 1 })
    } else if List.len(words) == 2 {
        match parse_seed(Commands.arg(words, 1)) {
            Ok(seed) => start_game(model, seed)
            Err(_) => { ..model, ok: Bool.False, message: "Try challenge or challenge 42 - the optional seed is a whole number and fixes the question sequence." }
        }
    } else {
        { ..model, ok: Bool.False, message: "Try challenge or challenge 42 - the optional seed is a whole number and fixes the question sequence." }
    }

restart_cmd : Model -> Model
restart_cmd = |model| start_game(model, if model.game_seed == 0 { 42 } else { model.game_seed + 1 })

challenge_help : Model -> Model
challenge_help = |model| {
    ..model,
    ok: Bool.True,
    extra_lines: if model.game_active {
        model.extra_lines
    } else {
        [
            "Challenge: challenge [seed] starts ${game_rounds.to_str()} rounds, 3 lives, goal ${game_goal.to_str()} pts.",
            "answer <value> (alias guess) scores by level plus streak; hint costs ${game_hint_cost.to_str()} pts; next advances (skipping costs a life).",
            "After the run ends, restart or next plays again. Conversions still work: mode, symbolic, umask, delta, table.",
        ]
    },
    message: help,
}

end_game : Model, U64, U64, U64, Bool, Str -> Model
end_game = |model, score, lives, streak, won, feedback| {
    ..model,
    extra_lines: [],
    rev: model.rev + 1,
    ok: won,
    message: "${feedback} ${if won { "YOU WIN!" } else { "GAME OVER." }} Score: ${score.to_str()} / Goal: ${game_goal.to_str()}. Type restart or next to play again.",
    game_active: Bool.True,
    game_over: Bool.True,
    game_won: won,
    game_score: score,
    game_lives: lives,
    game_streak: streak,
    game_feedback: feedback,
    game_answered: Bool.True,
}

advance_game : Model, U64, U64, U64, Str, Bool -> Model
advance_game = |model, score, lives, streak, feedback, ok| {
    q = make_question(model.game_seed, model.game_round + 1)
    {
        ..model,
        extra_lines: [],
        rev: model.rev + 1,
        ok,
        message: "${feedback} ${q.prompt}",
        game_round: model.game_round + 1,
        game_level: q.level,
        game_score: score,
        game_lives: lives,
        game_streak: streak,
        game_kind: q.kind,
        game_target: q.target,
        game_aux: q.aux,
        game_prompt: q.prompt,
        game_answer: q.answer,
        game_feedback: feedback,
        game_answered: Bool.False,
        game_hint_used: Bool.False,
    }
}

## 0 = unparseable for this question, 1 = correct, 2 = valid but wrong.
answer_outcome : Model, Str -> U64
answer_outcome = |model, given|
    if model.game_kind == 1 or model.game_kind == 3 {
        match parse_symbolic(given) {
            Ok(r) => if r.val == model.game_target { 1 } else { 2 }
            Err(_) => 0
        }
    } else {
        match parse_octal_flex(given) {
            Ok(r) => if r.val == model.game_target { 1 } else { 2 }
            Err(_) => 0
        }
    }

answer_game : Model, List(Str) -> Model
answer_game = |model, words|
    if !model.game_active {
        { ..model, ok: Bool.False, message: "No challenge running. Type challenge [seed] to start." }
    } else if model.game_over {
        { ..model, ok: Bool.False, message: "That run is over. Type restart or next to play again." }
    } else if model.game_answered {
        { ..model, ok: Bool.False, message: "Already answered - the answer was ${model.game_answer}. Type next." }
    } else if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Try answer <value>, e.g. answer 750 or answer rwxr-x--- (alias guess)." }
    } else {
        outcome = answer_outcome(model, Commands.arg(words, 1))
        if outcome == 0 {
            { ..model, ok: Bool.False, message: "That does not parse for this question, so it costs nothing. ${model.game_prompt}" }
        } else if outcome == 1 {
            points = 50 + 25 * model.game_level + 5 * model.game_streak
            score = model.game_score + points
            feedback = "Correct! +${points.to_str()} pts. Answer: ${model.game_answer}."
            if model.game_round >= game_rounds {
                end_game(model, score, model.game_lives, model.game_streak + 1, score >= game_goal, feedback)
            } else {
                { ..model, extra_lines: [], rev: model.rev + 1, ok: Bool.True, message: "${feedback} Type next.", game_score: score, game_streak: model.game_streak + 1, game_feedback: "${feedback} Type next.", game_answered: Bool.True }
            }
        } else {
            lives = if model.game_lives > 0 { model.game_lives - 1 } else { 0 }
            feedback = "Wrong. Answer: ${model.game_answer} (-1 life)."
            if lives == 0 or model.game_round >= game_rounds {
                end_game(model, model.game_score, lives, 0, lives > 0 and model.game_score >= game_goal, feedback)
            } else {
                { ..model, extra_lines: [], rev: model.rev + 1, ok: Bool.False, message: "${feedback} Type next.", game_lives: lives, game_streak: 0, game_feedback: "${feedback} Type next.", game_answered: Bool.True }
            }
        }
    }

hint_text : Model -> Str
hint_text = |model|
    if model.game_kind == 2 {
        "result is requested AND NOT mask ${octal_text(model.game_aux)}; the owner class of the result is ${class_text(model.game_target, 6)}."
    } else if model.game_kind == 3 or model.game_kind == 4 {
        "special bits are ${special_text(model.game_target)}; s/S marks setuid or setgid, t/T marks sticky, lowercase means exec is also set."
    } else if model.game_kind == 5 {
        "apply the clause class by class from ${octal_text(model.game_aux)}; the owner class starts as ${class_text(model.game_aux, 6)} and r=4, w=2, x=1 per digit."
    } else {
        "each class digit is r=4 + w=2 + x=1; the owner class is ${class_text(model.game_target, 6)}."
    }

hint_game : Model -> Model
hint_game = |model|
    if !model.game_active {
        { ..model, ok: Bool.False, message: "No challenge running. Type challenge [seed] to start." }
    } else if model.game_over {
        { ..model, ok: Bool.False, message: "That run is over. Type restart or next to play again." }
    } else if model.game_answered {
        { ..model, ok: Bool.False, message: "Already answered - the answer was ${model.game_answer}. Type next." }
    } else if model.game_hint_used {
        { ..model, ok: Bool.False, message: "Hint already used this round (no extra charge): ${hint_text(model)}" }
    } else {
        score = if model.game_score >= game_hint_cost { model.game_score - game_hint_cost } else { 0 }
        feedback = "Hint (-${game_hint_cost.to_str()} pts): ${hint_text(model)}"
        { ..model, extra_lines: [], rev: model.rev + 1, ok: Bool.True, message: feedback, game_score: score, game_feedback: feedback, game_hint_used: Bool.True }
    }

next_game : Model -> Model
next_game = |model|
    if !model.game_active {
        { ..model, ok: Bool.False, message: "No challenge running. Type challenge [seed] to start." }
    } else if model.game_over {
        restart_cmd(model)
    } else if !model.game_answered {
        lives = if model.game_lives > 0 { model.game_lives - 1 } else { 0 }
        feedback = "Skipped round ${model.game_round.to_str()}. Answer: ${model.game_answer} (-1 life)."
        if lives == 0 or model.game_round >= game_rounds {
            end_game(model, model.game_score, lives, 0, lives > 0 and model.game_score >= game_goal, feedback)
        } else {
            advance_game(model, model.game_score, lives, 0, feedback, Bool.False)
        }
    } else if model.game_round >= game_rounds {
        end_game(model, model.game_score, model.game_lives, model.game_streak, model.game_lives > 0 and model.game_score >= game_goal, model.game_feedback)
    } else {
        advance_game(model, model.game_score, model.game_lives, model.game_streak, model.game_feedback, Bool.True)
    }

records : Model -> Str
records = |model| {
    snap = snapshot_body(model)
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
        "\"graph_proposal\":${RocJson.quote(gp)}",
        "\"backup_manifest\":${backup_json}}",
    ], ",")
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

## Snapshot workspace state via Workspace.encode_lines (`ws1`), keeping
## empty pristine state as "".
snapshot_body : Model -> Str
snapshot_body = |model|
    if !model.has_value and Workspace.is_pristine(model.workspace) {
        ""
    } else {
        Workspace.encode_lines(model.last_cmd, model.workspace)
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
                game_active: Bool.False,
                game_over: Bool.False,
                game_won: Bool.False,
                game_seed: 0,
                game_round: 0,
                game_level: 0,
                game_score: 0,
                game_lives: 0,
                game_streak: 0,
                game_kind: 0,
                game_target: 0,
                game_aux: 0,
                game_prompt: "",
                game_answer: "",
                game_feedback: "",
                game_answered: Bool.False,
                game_hint_used: Bool.False,
            }
        }
    }
}

restore_body : Str -> Model
restore_body = |text| {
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
    "Octal: 750",
    "Symbolic: rwxr-x---",
    "Owner: rwx (7)",
    "Group: r-x (5)",
    "Other: --- (0)",
]
expect lines(update(init(0), 1, "symbolic rwxr-x---")) == [
    "Octal: 750",
    "Symbolic: rwxr-x---",
    "Owner: rwx (7)",
    "Group: r-x (5)",
    "Other: --- (0)",
]
expect lines(update(init(0), 1, "umask 022 666")) == [
    "Requested: 666",
    "Umask: 022",
    "Result: 644",
    "Symbolic: rw-r--r--",
]
expect lines(update(init(0), 1, "umask 022 777")) == [
    "Requested: 777",
    "Umask: 022",
    "Result: 755",
    "Symbolic: rwxr-xr-x",
]
expect lines(update(init(0), 1, "mode 000")) == [
    "Octal: 000",
    "Symbolic: ---------",
    "Owner: --- (0)",
    "Group: --- (0)",
    "Other: --- (0)",
]
expect !update(init(0), 1, "mode 888").ok
expect !update(init(0), 1, "mode 75").ok
expect !update(init(0), 1, "symbolic rwxr-x--y").ok
expect !update(init(0), 1, "symbolic rwxr-x--").ok
expect !update(init(0), 1, "umask 022 888").ok
expect update(example(init(0)), 1, "mode 888").value == 488
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "umask 022 666"))) == update(init(0), 1, "umask 022 666")
expect restore_body(snapshot_body(update(init(0), 1, "symbolic rwxr-x---"))).value == 488
expect Str.contains(records(example(init(0))), "rwxr-x---")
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
        and restore_body(snapshot_body(m4)).value == m4.value
        and restore_body(snapshot_body(m4)).workspace == m4.workspace
        and restore_body(snapshot_body(m4)).rev == m4.rev
        and !List.any(Str.to_utf8(stdio_view(tbl)), |b| b == 27)
}

# Challenge: seeded determinism, live HUD, and the button row in the view.
expect {
    c1 = update(init(0), 1, "challenge 42")
    c2 = update(init(0), 1, "challenge 42")
    c1.game_prompt == c2.game_prompt
        and c1.game_answer == c2.game_answer
        and c1.game_round == 1
        and c1.game_level == 1
        and c1.game_lives == 3
        and Str.contains(view(c1), "[Challenge] [Hint] [Next] [Help]")
        and Str.contains(view(c1), "Score: 0 / Goal: 500")
        and Str.contains(view(c1), "Streak: 0")
        and Str.contains(view(c1), "Level: 1")
        and Str.contains(view(c1), "Lives: 3")
        and Str.contains(stdio_view(c1), "[Challenge] [Hint] [Next] [Help]")
}

# Challenge: play to completion - hint costs points, next escalates levels,
# final answer ends the run in a win over the goal.
expect {
    s0 = update(init(0), 1, "challenge 42")
    a1 = update(s0, 1, "answer ${s0.game_answer}")
    n1 = update(a1, 1, "next")
    h2 = update(n1, 1, "hint")
    a2 = update(h2, 1, "answer ${h2.game_answer}")
    n2 = update(a2, 1, "next")
    a3 = update(n2, 1, "answer ${n2.game_answer}")
    n3 = update(a3, 1, "next")
    a4 = update(n3, 1, "answer ${n3.game_answer}")
    n4 = update(a4, 1, "next")
    a5 = update(n4, 1, "answer ${n4.game_answer}")
    n5 = update(a5, 1, "next")
    a6 = update(n5, 1, "answer ${n5.game_answer}")
    n6 = update(a6, 1, "next")
    a7 = update(n6, 1, "answer ${n6.game_answer}")
    n7 = update(a7, 1, "next")
    a8 = update(n7, 1, "answer ${n7.game_answer}")
    a1.game_score == 75
        and h2.game_score == 50
        and h2.game_hint_used
        and n2.game_round == 3
        and n2.game_level == 2
        and n4.game_level == 3
        and n6.game_level == 4
        and a8.game_over
        and a8.game_won
        and a8.game_score == 1015
        and a8.game_streak == 8
        and Str.contains(view(a8), "YOU WIN!")
}

# Challenge: wrong answers cost lives, danger shows on the last life, losing
# ends the run, and both next and restart start a fresh run afterwards.
expect {
    s0 = update(init(0), 1, "challenge 7")
    w1 = update(s0, 1, "answer 000")
    n1 = update(w1, 1, "next")
    w2 = update(n1, 1, "answer ---------")
    n2 = update(w2, 1, "next")
    wrong3 = if n2.game_answer == "000" { "777" } else { "000" }
    w3 = update(n2, 1, "answer ${wrong3}")
    via_next = update(w3, 1, "next")
    via_restart = update(w3, 1, "restart")
    w1.game_lives == 2
        and w2.game_lives == 1
        and Str.contains(view(w2), "DANGER: last life")
        and w3.game_lives == 0
        and w3.game_over
        and !w3.game_won
        and Str.contains(view(w3), "GAME OVER")
        and via_next.game_active
        and !via_next.game_over
        and via_next.game_round == 1
        and via_next.game_lives == 3
        and via_next.game_score == 0
        and via_restart.game_round == 1
        and via_restart.game_seed == 8
}

# Challenge aliases and guards; conversions and legacy restore still work.
expect {
    s0 = update(init(0), 1, "challenge 42")
    guessed = update(s0, 1, "guess ${s0.game_answer}")
    bad_format = update(s0, 1, "answer xyz")
    skipped = update(s0, 1, "next")
    skipped2 = update(skipped, 1, "skip")
    converted = update(s0, 1, "mode 750")
    helped = update(init(0), 1, "help")
    guessed.game_streak == 1
        and guessed.game_score == 75
        and !bad_format.ok
        and bad_format.game_lives == 3
        and !bad_format.game_answered
        and skipped.game_round == 2
        and skipped.game_lives == 2
        and skipped2.game_round == 3
        and skipped2.game_level == 2
        and converted.value == 488
        and converted.game_active
        and Str.contains(helped.message, "challenge")
        and !update(init(0), 1, "answer 750").ok
        and !update(init(0), 1, "hint").ok
        and restore_body("mode 750").value == 488
        and restore_body("symbolic rwxr-x---").value == 488
        and restore_body(snapshot_body(example(init(0)))) == example(init(0))
}
