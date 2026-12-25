import kit.Commands
import kit.Panel
import shared.Portions
import foundation.Ratio
import util.Workspace
import lib.RocText
import util.WorkspaceLine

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
panel = |model| { app_id, title, lines: List.concat(lines(model), challenge_lines(model)), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Compare a 24-inch 1080p display")

stdio_view : Model -> Str
stdio_view = |model| {
    raw_lines = if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n")))
    } else {
        Str.split_on(Panel.text(panel(model)), "\n")
    }
    format_ascii_lines(raw_lines, 78)
}

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "The diagonal is the visible panel, not the bezel. Scaling changes the pixel grid, not the panel size. ${help} ${challenge_help} ${workspace_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| {
    verb = Commands.arg(words, 0)
    if verb == "challenge" or verb == "Challenge" {
        start_challenge(model)
    } else if verb == "next" or verb == "Next" {
        next_round(model)
    } else if verb == "hint" or verb == "Hint" {
        take_hint(model)
    } else if verb == "answer" or verb == "Answer" {
        take_answer(model, words)
    } else if verb == "Help" {
        { ..model, ok: Bool.True, message: "${help} ${challenge_help} ${workspace_help}" }
    } else if verb == "Reset" {
        init(0)
    } else {
        match apply_workspace(model, words) {
            Handled(next) => next
            NotWorkspace => apply(model, words)
        }
    }
}

Model : {
    px : U64,
    py : U64,
    diagonal : U64,
    scale : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    round : U64,
    phase : U64,
    score : U64,
    streak : U64,
    wins : U64,
    losses : U64,
    tries : U64,
    hints : U64,
}

title = "Screen DPI and Aspect Ratio"
app_id = "screen-dpi-aspect"
help = "Enter screen WIDTH HEIGHT DIAGONAL [SCALE]. Try screen 1920 1080 24 50."
challenge_help = "Challenge: challenge starts 6 rounds, answer N guesses, hint costs 15, next advances."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |_seed| { px: 0, py: 0, diagonal: 0, scale: 100, message: help, ok: Bool.True, workspace: empty_workspace, round: 0, phase: 0, score: 0, streak: 0, wins: 0, losses: 0, tries: 0, hints: 0 }

example : Model -> Model
example = |model| apply(model, ["screen", "1920", "1080", "24", "50"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    count = List.len(words)
    px = Portions.amount(Commands.arg(words, 1), 0)
    py = Portions.amount(Commands.arg(words, 2), 0)
    diagonal = Portions.amount(Commands.arg(words, 3), 2)
    scale = if count == 4 { 100 } else { Portions.amount(Commands.arg(words, 4), 0) }
    if Commands.arg(words, 0) != "screen" or (count != 4 and count != 5) {
        { ..model, ok: Bool.False, message: help }
    } else if px < 1 or px > 16384 or py < 1 or py > 16384 {
        { ..model, ok: Bool.False, message: "Width and height must be 1 to 16384 whole pixels." }
    } else if diagonal < 1 or diagonal > 100000 {
        { ..model, ok: Bool.False, message: "Use a diagonal of 0.01 to 1000.00 inches, at up to two decimals." }
    } else if scale < 1 or scale > 400 {
        { ..model, ok: Bool.False, message: "Use a whole-number scale from 1 to 400 percent." }
    } else {
        base = {
            ..model,
            px,
            py,
            diagonal,
            scale,
            ok: Bool.True,
            message: "Estimated from the displayed pixel grid and panel diagonal.",
            workspace: model.workspace,
        }
        input = legacy_snapshot(base)
        summary = calc_summary(base)
        committed = Workspace.commit(model.workspace, { input, summary })
        next_ws = Workspace.record_entry(committed, calc_label(base), input, summary)
        { ..base, workspace: next_ws }
    }
}

fixed : U64, U64 -> Str
fixed = |value, factor| {
    tail = value % factor
    suffix = if factor == 100 and tail < 10 { "0${tail.to_str()}" } else { tail.to_str() }
    "${(value / factor).to_str()}.${suffix}"
}

# Integer root, with an exclusive upper bound and no squared midpoint overflow.
search_root : U64, U64, U64 -> U64
search_root = |n, lo, hi| {
    if hi - lo <= 1 { lo } else {
        mid = lo + (hi - lo) / 2
        if mid > n / mid { search_root(n, lo, mid) } else { search_root(n, mid, hi) }
    }
}

root : U64 -> U64
root = |n| search_root(n, 0, n + 1)

# Compare to the exact half-step by squaring both nonnegative sides.
# Even 400% × 16384 per side keeps squared_density * 4 below 2^64.
density : U64, U64 -> U64
density = |sum_squares, diagonal| {
    squared_density = sum_squares * 1000000
    floor = root(squared_density) / diagonal
    edge = (2 * floor + 1) * diagonal
    if 4 * squared_density >= edge * edge { floor + 1 } else { floor }
}

# Largest component is 16384 * 100000, whose square times four fits U64.
dimension : U64, U64, U64 -> U64
dimension = |pixels, diagonal, sum_squares| {
    numerator = pixels * diagonal
    squared = numerator * numerator
    floor = root(squared / sum_squares)
    edge = 2 * floor + 1
    if 4 * squared >= edge * edge * sum_squares { floor + 1 } else { floor }
}

bounded_scale : U64, U64 -> U64
bounded_scale = |pixels, scale| {
    result = (pixels * scale + 50) / 100
    if result < 1 { 1 } else { result }
}

lines : Model -> List(Str)
lines = |m| {
    if m.px == 0 { [] } else {
        squared = m.px * m.px + m.py * m.py
        aspect = match Ratio.reduce(m.px, m.py) {
            Ok(ratio) => "${ratio.numerator.to_str()}:${ratio.denominator.to_str()}"
            Err(_) => "unavailable"
        }
        w = dimension(m.px, m.diagonal, squared)
        h = dimension(m.py, m.diagonal, squared)
        ppi = density(squared, m.diagonal)
        sx = bounded_scale(m.px, m.scale)
        sy = bounded_scale(m.py, m.scale)
        scaled_ppi = density(sx * sx + sy * sy, m.diagonal)
        [
            "Density: ${fixed(ppi, 10)} PPI",
            "Aspect ratio: ${aspect}",
            "Physical size: ${fixed(w, 100)} by ${fixed(h, 100)} in",
            "At ${m.scale.to_str()}%: ${sx.to_str()} by ${sy.to_str()} px (${fixed(scaled_ppi, 10)} PPI on this panel)",
        ]
    }
}

calc_label : Model -> Str
calc_label = |m| if m.px == 0 { "" } else {
    "${m.px.to_str()}x${m.py.to_str()} ${fixed(m.diagonal, 100)}in @${m.scale.to_str()}%"
}

calc_summary : Model -> Str
calc_summary = |m| Str.join_with(lines(m), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |m| if m.px == 0 { "" } else {
    "screen ${m.px.to_str()} ${m.py.to_str()} ${fixed(m.diagonal, 100)} ${m.scale.to_str()}"
}

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ ..model, px: 0, py: 0, diagonal: 0, scale: 100, message: help, ok: Bool.True, workspace: model.workspace })
    } else {
        words = Str.split_on(text, " ")
        count = List.len(words)
        px = Portions.amount(Commands.arg(words, 1), 0)
        py = Portions.amount(Commands.arg(words, 2), 0)
        diagonal = Portions.amount(Commands.arg(words, 3), 2)
        scale = if count == 4 { 100 } else { Portions.amount(Commands.arg(words, 4), 0) }
        if Commands.arg(words, 0) != "screen" or (count != 4 and count != 5) or px < 1 or px > 16384 or py < 1 or py > 16384 or diagonal < 1 or diagonal > 100000 or scale < 1 or scale > 400 {
            Err(BadState)
        } else {
            Ok({
                ..model,
                px,
                py,
                diagonal,
                scale,
                ok: Bool.True,
                message: "Estimated from the displayed pixel grid and panel diagonal.",
                workspace: model.workspace,
            })
        }
    }
}

active_entry : Model -> Try(Workspace.Entry, [NoActive])
active_entry = |model| {
    input = legacy_snapshot(model)
    if input == "" {
        Err(NoActive)
    } else {
        match List.first(Workspace.recent_entries(model.workspace)) {
            Ok(latest) if latest.input == input => Ok(latest)
            _ => Ok({ seq: 0, label: calc_label(model), input, summary: calc_summary(model) })
        }
    }
}

apply_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
apply_workspace = |model, words| WorkspaceLine.apply(model, words, app_id, { snapshot: legacy_snapshot, summary: calc_summary, active: active_entry, replay: apply_domain_only, compare: compare_slots })

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| match slot {
    Empty => "Slot ${label}: empty"
    Pinned(e) => "Slot ${label}: #${e.seq.to_str()} ${e.label} [${e.input}] -> ${e.summary}"
}

compare_slots : Model -> Model
compare_slots = |model| {
    ws = model.workspace
    if Workspace.has_comparison(ws) {
        { ..model, ok: Bool.True, message: "Compare A vs B | ${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
    } else {
        match (ws.slot_a, ws.slot_b) {
            (Empty, Empty) => { ..model, ok: Bool.False, message: "Nothing pinned. Use pin a and pin b to compare two calculations." }
            _ => { ..model, ok: Bool.False, message: "${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
        }
    }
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

snapshot_body : Model -> Str
snapshot_body = |m| {
    plain = plain_snapshot(m)
    if m.round == 0 {
        plain
    } else {
        "ch1\n${m.round.to_str()} ${m.phase.to_str()} ${m.score.to_str()} ${m.streak.to_str()} ${m.wins.to_str()} ${m.losses.to_str()} ${m.tries.to_str()} ${m.hints.to_str()}\n${plain}"
    }
}

plain_snapshot : Model -> Str
plain_snapshot = |m| {
    legacy = legacy_snapshot(m)
    if legacy == "" and Workspace.is_pristine(m.workspace) {
        ""
    } else if legacy != "" and Workspace.is_single_calculation(m.workspace, legacy) {
        legacy
    } else {
        encode_ws_snapshot(legacy, m.workspace)
    }
}

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "ch1\n") {
        restore_challenge(text)
    } else {
        restore_plain(text)
    }
}

restore_plain : Str -> Model
restore_plain = |text| {
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "screen ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

# --- Challenge game: six deterministic rounds, no randomness. ---
# phase: 0 off, 1 answering, 2 round decided, 3 finished.

round_info : U64 -> { goal : Str, answer : U64, tol : U64, hint_text : Str, points : U64 }
round_info = |round| {
    if round == 1 {
        { goal: "1920x1080 on 24in: whole PPI?", answer: 92, tol: 1, hint_text: "Diagonal pixels are about 2203; divide by 24.", points: 100 }
    } else if round == 2 {
        { goal: "3840px wide at 50% scale: scaled width?", answer: 1920, tol: 0, hint_text: "50% keeps exactly half the pixels.", points: 125 }
    } else if round == 3 {
        { goal: "3840x2160 on 32in: whole PPI?", answer: 138, tol: 1, hint_text: "Diagonal pixels are about 4406; divide by 32.", points: 150 }
    } else if round == 4 {
        { goal: "1920x1080 24in width, tenths of an inch?", answer: 209, tol: 2, hint_text: "A 16:9 width is about 0.872 of the diagonal.", points: 175 }
    } else if round == 5 {
        { goal: "5120x2880 on 27in: whole PPI?", answer: 218, tol: 1, hint_text: "Diagonal pixels are about 5874; divide by 27.", points: 200 }
    } else {
        { goal: "2560x1440 27in at 150%: scaled PPI x10?", answer: 1632, tol: 5, hint_text: "Scaled grid is 3840x2160; diagonal about 4406.", points: 250 }
    }
}

grade : Model -> Str
grade = |m| {
    if m.score >= 1000 { "S" } else if m.score >= 800 { "A" } else if m.score >= 600 { "B" } else if m.score >= 400 { "C" } else { "D" }
}

spend : U64, U64 -> U64
spend = |score, cost| if score >= cost { score - cost } else { 0 }

round_prompt : Model -> Str
round_prompt = |m| "Round ${m.round.to_str()}/6: ${round_info(m.round).goal} Use answer N. Tries: ${m.tries.to_str()}."

status_message : Model -> Str
status_message = |m| {
    if m.phase == 1 {
        round_prompt(m)
    } else if m.phase == 3 {
        "Challenge complete! Grade ${grade(m)}, score ${m.score.to_str()}, wins ${m.wins.to_str()}/6. Type challenge to replay."
    } else {
        "Round ${m.round.to_str()} decided. Score ${m.score.to_str()}. Press Next."
    }
}

start_challenge : Model -> Model
start_challenge = |model| {
    started = { ..model, round: 1, phase: 1, score: 0, streak: 0, wins: 0, losses: 0, tries: 3, hints: 0, ok: Bool.True, message: "" }
    { ..started, message: "Challenge started! ${round_prompt(started)}" }
}

next_round : Model -> Model
next_round = |model| {
    if model.phase == 0 {
        start_challenge(model)
    } else if model.phase == 1 {
        { ..model, ok: Bool.False, message: "WARNING: round ${model.round.to_str()} is live with ${model.tries.to_str()} tries left. Answer first, or hint (-15)." }
    } else if model.phase == 3 {
        { ..model, ok: Bool.False, message: "Challenge complete! Grade ${grade(model)}, score ${model.score.to_str()}. Type challenge to replay." }
    } else {
        advanced = { ..model, round: model.round + 1, phase: 1, tries: 3, ok: Bool.True, message: "" }
        { ..advanced, message: "Escalating! ${round_prompt(advanced)}" }
    }
}

take_hint : Model -> Model
take_hint = |model| {
    if model.phase != 1 {
        { ..model, ok: Bool.False, message: "No live round for a hint. Type challenge to start." }
    } else {
        hinted = { ..model, score: spend(model.score, 15), hints: model.hints + 1, ok: Bool.True, message: "" }
        { ..hinted, message: "Hint (-15, score ${hinted.score.to_str()}): ${round_info(model.round).hint_text}" }
    }
}

take_answer : Model, List(Str) -> Model
take_answer = |model, words| {
    guess = Portions.amount(Commands.arg(words, 1), 0)
    info = round_info(model.round)
    diff = if guess >= info.answer { guess - info.answer } else { info.answer - guess }
    if model.phase != 1 {
        { ..model, ok: Bool.False, message: "No live round. Type challenge to start, or next to advance." }
    } else if List.len(words) != 2 or guess == 0 {
        { ..model, ok: Bool.False, message: "Answer with one whole number, e.g. answer 92. No penalty." }
    } else if diff <= info.tol {
        earned = if diff == 0 { info.points } else { info.points / 2 }
        bonus = model.streak * 10
        won = { ..model, score: model.score + earned + bonus, streak: model.streak + 1, wins: model.wins + 1, phase: if model.round >= 6 { 3 } else { 2 }, ok: Bool.True, message: "" }
        verdict = if diff == 0 { "Exact!" } else { "Close enough (answer ${info.answer.to_str()})!" }
        if won.phase == 3 {
            { ..won, message: "${verdict} +${(earned + bonus).to_str()} points. Challenge complete! Grade ${grade(won)}, score ${won.score.to_str()}, wins ${won.wins.to_str()}/6." }
        } else {
            { ..won, message: "${verdict} +${(earned + bonus).to_str()} points (streak bonus ${bonus.to_str()}). Score ${won.score.to_str()}. Press Next." }
        }
    } else if model.tries <= 1 {
        lost = { ..model, score: spend(model.score, 10), streak: 0, losses: model.losses + 1, tries: 0, phase: if model.round >= 6 { 3 } else { 2 }, ok: Bool.False, message: "" }
        if lost.phase == 3 {
            { ..lost, message: "DANGER: out of tries, round lost (answer ${info.answer.to_str()}). Challenge complete! Grade ${grade(lost)}, score ${lost.score.to_str()}, wins ${lost.wins.to_str()}/6." }
        } else {
            { ..lost, message: "DANGER: out of tries, round lost (answer ${info.answer.to_str()}). Score ${lost.score.to_str()}. Press Next." }
        }
    } else {
        hurt = { ..model, score: spend(model.score, 10), streak: 0, tries: model.tries - 1, ok: Bool.False, message: "" }
        { ..hurt, message: "WARNING: wrong (-10, score ${hurt.score.to_str()}). ${hurt.tries.to_str()} tries left - danger grows!" }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| {
    score_line = "Score: ${m.score.to_str()} | Streak: ${m.streak.to_str()} | Wins: ${m.wins.to_str()} Losses: ${m.losses.to_str()} | Tries: ${m.tries.to_str()}"
    goal_line = if m.phase == 0 {
        "Goal: 6 rounds of PPI, size and scale. Type challenge!"
    } else if m.phase == 1 {
        "Goal round ${m.round.to_str()}/6: ${round_info(m.round).goal}"
    } else if m.phase == 3 {
        "Goal complete: grade ${grade(m)}, wins ${m.wins.to_str()}/6. Challenge replays."
    } else {
        "Goal round ${m.round.to_str()}/6 decided. Press Next to escalate."
    }
    [score_line, goal_line, "[Challenge] [Next] [Hint] [Help] [Reset]"]
}

restore_challenge : Str -> Model
restore_challenge = |text| {
    parts = Str.split_on(text, "\n")
    nums = Str.split_on(Commands.arg(parts, 1), " ")
    round = Portions.amount(Commands.arg(nums, 0), 0)
    phase = Portions.amount(Commands.arg(nums, 1), 0)
    score = Portions.amount(Commands.arg(nums, 2), 0)
    streak = Portions.amount(Commands.arg(nums, 3), 0)
    wins = Portions.amount(Commands.arg(nums, 4), 0)
    losses = Portions.amount(Commands.arg(nums, 5), 0)
    tries = Portions.amount(Commands.arg(nums, 6), 0)
    hints = Portions.amount(Commands.arg(nums, 7), 0)
    if List.len(nums) != 8 or round < 1 or round > 6 or phase < 1 or phase > 3 or score > 10000 or streak > 6 or wins > 6 or losses > 6 or tries > 3 or hints > 100 {
        init(0)
    } else {
        plain = Str.join_with(List.drop_first(parts, 2), "\n")
        base = restore_plain(plain)
        restored = { ..base, round, phase, score, streak, wins, losses, tries, hints, ok: Bool.True, message: "" }
        { ..restored, message: status_message(restored) }
    }
}

encode_ws_snapshot : Str, Workspace.State -> Str
encode_ws_snapshot = |command, ws| Workspace.encode_lines(command, ws)

decode_ws_snapshot : Str -> Try(Model, [BadSnapshot])
decode_ws_snapshot = |text| match Workspace.decode_lines(text, empty_workspace) {
    Ok(saved) => match apply_domain_only(init(0), saved.command) {
        Ok(domain) => Ok({ ..domain, workspace: saved.state })
        Err(_) => Err(BadSnapshot)
    }
    Err(_) => Err(BadSnapshot)
}

sanitize_ascii : Str -> Str
sanitize_ascii = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |out, b| {
        if b == 9 {
            List.append(out, 32)
        } else if b >= 32 and b <= 126 {
            List.append(out, b)
        } else if b >= 128 {
            List.append(out, 63)
        } else {
            out
        }
    })
    Str.from_utf8_lossy(bytes)
}

chunk_ascii : List(U8), U64, List(Str) -> List(Str)
chunk_ascii = |bytes, width, acc| {
    len = List.len(bytes)
    if len == 0 {
        acc
    } else if len <= width {
        List.append(acc, Str.from_utf8_lossy(bytes))
    } else {
        head = List.sublist(bytes, { start: 0, len: width })
        tail = List.drop_first(bytes, width)
        chunk_ascii(tail, width, List.append(acc, Str.from_utf8_lossy(head)))
    }
}

wrap_ascii_line : Str, U64 -> List(Str)
wrap_ascii_line = |raw_line, max_cols| {
    clean = sanitize_ascii(raw_line)
    if Str.count_utf8_bytes(clean) <= max_cols {
        [clean]
    } else {
        tokens = List.fold(Str.split_on(clean, " "), [], |acc, word| {
            if Str.count_utf8_bytes(word) <= max_cols {
                List.append(acc, word)
            } else {
                List.concat(acc, chunk_ascii(Str.to_utf8(word), max_cols, []))
            }
        })
        folded = List.fold(tokens, { out: [], cur: "" }, |st, tok| {
            cur_len = Str.count_utf8_bytes(st.cur)
            tok_len = Str.count_utf8_bytes(tok)
            if cur_len == 0 {
                { ..st, cur: tok }
            } else if cur_len + 1 + tok_len <= max_cols {
                { ..st, cur: "${st.cur} ${tok}" }
            } else {
                { out: List.append(st.out, st.cur), cur: tok }
            }
        })
        if folded.cur == "" and List.is_empty(folded.out) {
            [""]
        } else if folded.cur == "" {
            folded.out
        } else {
            List.append(folded.out, folded.cur)
        }
    }
}

format_ascii_lines : List(Str), U64 -> Str
format_ascii_lines = |raw_lines, max_cols| {
    wrapped = List.fold(raw_lines, [], |acc, line| List.concat(acc, wrap_ascii_line(line, max_cols)))
    Str.join_with(wrapped, "\n")
}

is_ascii_78 : Str -> Bool
is_ascii_78 = |text| {
    bytes_ok = List.all(Str.to_utf8(text), |b| b == 10 or (b >= 32 and b <= 126))
    lines_ok = List.all(Str.split_on(text, "\n"), |line| Str.count_utf8_bytes(line) <= 78)
    bytes_ok and lines_ok
}

## Oracle: sqrt(1920² + 1080²) / 24 = 91.7878... PPI at 16:9.
expect lines(example(init(0))) == [
    "Density: 91.8 PPI", "Aspect ratio: 16:9", "Physical size: 20.92 by 11.77 in",
    "At 50%: 960 by 540 px (45.9 PPI on this panel)",
]
## A 3-4-5 triangle is exact, including its portrait aspect.
expect lines(restore_body("screen 3 4 5")) == [
    "Density: 1.0 PPI", "Aspect ratio: 3:4", "Physical size: 3.00 by 4.00 in",
    "At 100%: 3 by 4 px (1.0 PPI on this panel)",
]
expect lines(init(0)) == [] and snapshot_body(init(0)) == ""
expect snapshot_body(restore_body("screen 16384 16384 1000.00 400")) == "screen 16384 16384 1000.00 400"
expect Commands.arg(lines(restore_body("screen 16384 16384 1000 400")), 3) == "At 400%: 65536 by 65536 px (92.7 PPI on this panel)"
expect List.all(["screen 0 1 1", "screen 1 16385 1", "screen 1.5 12 2", "screen 1 1 0", "screen 1 1 1000.01", "screen 1 1 2.123", "screen 1 1 2 0", "screen 1 1 2 401", "screen 1 nope 2", "screen 1 1"], |text| !restore_body(text).ok)
expect {
    m = example(init(3))
    rejected = update(m, 1, "screen not pixels")
    !rejected.ok and snapshot_body(rejected) == snapshot_body(m) and lines(rejected) == lines(m)
        and restore_body(snapshot_body(m)) == m and snapshot_body(update(m, 1, "reset")) == ""
        and Str.contains(records(m), app_id) and Str.contains(stdio_view(m), title)
        and Str.contains(view(m), title) and wants(m) == "{}"
}

## Workspace oracles: presets, history ring, A/B compare, undo/redo, exports, ws1 snapshot, ASCII view.
expect snapshot_body(example(init(0))) == "screen 1920 1080 24.00 50"
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save desktop")
    m3 = update(m2, 1, "screen 2560 1440 27 100")
    m4 = update(m3, 1, "presets")
    m5 = update(m3, 1, "preset load desktop")
    m6 = update(m5, 1, "preset del desktop")
    m2.ok and m4.ok and Str.contains(m4.message, "desktop") and
        lines(m5) == lines(m1) and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace)) and
        !update(m6, 1, "preset load desktop").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "screen 2560 1440 27 100")
    h1 = update(m2, 1, "history")
    h2 = update(m2, 1, "history clear")
    h3 = update(h2, 1, "history")
    m3 = update(h2, 1, "screen 3840 2160 32 150")
    h1.ok and Str.starts_with(h1.message, "History (newest first): #2 ") and Str.contains(h1.message, "#1 ") and
        h2.ok and List.is_empty(Workspace.recent_entries(h2.workspace)) and
        Str.contains(h3.message, "empty") and m3.workspace.next_seq == 4
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "screen 2560 1440 27 100")
    m4 = update(m3, 1, "pin b")
    m5 = update(m4, 1, "history clear")
    cmp = update(m5, 1, "compare")
    m2.ok and m4.ok and cmp.ok and
        Str.contains(cmp.message, "91.8 PPI") and Str.contains(cmp.message, "108.8 PPI") and
        !update(init(0), 1, "compare").ok and !update(m2, 1, "compare").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "screen 2560 1440 27 100")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2) and
        !update(u0, 1, "undo").ok and !update(r2, 1, "redo").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save desktop")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:screen-dpi-aspect:preset:desktop\t") and
        !update(m2, 1, "export toml").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save desktop")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "screen 2560 1440 27 100")
    m5 = update(m4, 1, "pin b")
    restored = restore_body(snapshot_body(m5))
    Str.starts_with(snapshot_body(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}
expect {
    restore_body("ws1\nbad") == init(0) and
        restore_body("ws1\nstate\t%ZZ\ncaps\t32\t64\t1\nactive\t\t") == init(0) and
        restore_body("ws1\nstate\tscreen 0 1 1\ncaps\t32\t64\t1\nactive\t\t") == init(0) and
        restore_body("ws1\nstate\t\ncaps\t32\t64\t0\nactive\t\t") == init(0) and
        restore_body("bad data") == init(0)
}
expect {
    m0 = init(0)
    m1 = example(m0)
    m2 = update(m1, 1, "help")
    m3 = update(m1, 1, "preset save desktop")
    m4 = update(m3, 1, "export md")
    m5 = update(m3, 1, "export json")
    m6 = update(m3, 1, "pin a")
    m7 = update(m6, 1, "screen 2560 1440 27 100")
    m8 = update(m7, 1, "pin b")
    m9 = update(m8, 1, "compare")
    List.all([m0, m1, m2, m4, m5, m9], |m| is_ascii_78(stdio_view(m)))
}
expect {
    esc_text = Str.from_utf8_lossy([27, 91, 51, 49, 109, 100, 112, 105, 195, 169])
    clean = sanitize_ascii(esc_text)
    !List.contains(Str.to_utf8(clean), 27) and List.all(Str.to_utf8(clean), |b| b >= 32 and b <= 126)
}
expect !update(init(0), 1, "preset save   ").ok
expect !update(init(0), 1, "pin c").ok
expect !update(init(0), 1, "history extra").ok
expect !update(init(0), 1, "undo extra").ok
expect !update(init(0), 1, "redo extra").ok
expect Str.contains(Commands.arg(lines(restore_body("screen 3840 2160 32 100")), 0), "137.7 PPI")

## Challenge oracles: start, win, wrong/lose, hint, escalation, full win, snapshot.
expect {
    c = update(init(0), 1, "challenge")
    c.ok and c.round == 1 and c.phase == 1 and c.tries == 3 and
        Str.contains(c.message, "Round 1/6") and Str.contains(view(c), "[Challenge] [Next] [Hint] [Help] [Reset]") and
        Str.contains(view(c), "Score: 0")
}
expect {
    c1 = update(update(init(0), 1, "challenge"), 1, "answer 92")
    c2 = update(c1, 1, "next")
    c3 = update(c2, 1, "answer 1920")
    c1.ok and c1.score == 100 and c1.wins == 1 and c1.phase == 2 and
        c2.round == 2 and c2.phase == 1 and c3.score == 235 and c3.streak == 2
}
expect {
    w1 = update(update(init(0), 1, "challenge"), 1, "answer 10")
    w2 = update(w1, 1, "answer 10")
    w3 = update(w2, 1, "answer 10")
    !w1.ok and Str.contains(w1.message, "WARNING") and w1.tries == 2 and
        !w3.ok and Str.contains(w3.message, "DANGER") and w3.phase == 2 and
        w3.losses == 1 and w3.score == 0 and w3.tries == 0
}
expect {
    h1 = update(update(update(init(0), 1, "challenge"), 1, "answer 92"), 1, "next")
    h2 = update(h1, 1, "hint")
    h2.ok and h2.score == 85 and h2.hints == 1 and Str.contains(h2.message, "Hint (-15")
}
expect {
    s1 = update(init(0), 1, "challenge")
    s2 = update(s1, 1, "answer 92")
    s3 = update(s2, 1, "next")
    s4 = update(s3, 1, "answer 1920")
    s5 = update(s4, 1, "next")
    s6 = update(s5, 1, "answer 138")
    s7 = update(s6, 1, "next")
    s8 = update(s7, 1, "answer 209")
    s9 = update(s8, 1, "next")
    s10 = update(s9, 1, "answer 218")
    s11 = update(s10, 1, "next")
    s12 = update(s11, 1, "answer 1632")
    s12.ok and s12.phase == 3 and s12.wins == 6 and s12.score == 1150 and
        Str.contains(s12.message, "Grade S") and Str.contains(view(s12), "Goal complete")
}
expect {
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "answer 92")
    m3 = update(m2, 1, "next")
    m4 = update(m3, 1, "hint")
    restored = restore_body(snapshot_body(m4))
    Str.starts_with(snapshot_body(m4), "ch1\n") and snapshot_body(restored) == snapshot_body(m4) and
        restored.round == 2 and restored.score == 85 and restored.hints == 1 and
        lines(restored) == lines(m4) and restored.workspace == m4.workspace
}
expect {
    legacy = restore_body("screen 1920 1080 24.00 50")
    legacy.round == 0 and snapshot_body(legacy) == "screen 1920 1080 24.00 50" and
        restore_body("ch1\n9 9 0 0 0 0 3 0\n") == init(0) and
        !update(init(0), 1, "answer 92").ok and
        update(init(0), 1, "next").round == 1
}
expect {
    near = update(update(init(0), 1, "challenge"), 1, "answer 91")
    near.ok and near.score == 50 and near.wins == 1 and is_ascii_78(stdio_view(near))
}
