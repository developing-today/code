import lib.RocNum
import kit.Commands
import kit.Panel
import shared.Portions
import foundation.Ratio
import util.Workspace
import lib.RocText
import util.WorkspaceLine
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
panel = |model| { app_id, title, lines: List.concat(display_lines(model), challenge_lines(model)), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Compare display density, size and scaling")

stdio_view : Model -> Str
stdio_view = |model| {
    raw_lines = if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        List.concat(head, List.concat(display_lines(model), Str.split_on(model.message, "\n")))
    } else {
        Str.split_on(Panel.text(panel(model)), "\n")
    }
    format_ascii_lines(raw_lines, 78)
}

records : Model -> Str
records = |model| Panel.records(panel(model))

# Junk is a loud ERROR with zero state change, including the empty,
# multiline and over-long inputs dispatch would otherwise reject quietly.
# reset/help/example are routed to run_words ourselves: dispatch
# intercepting exact lowercase reset would bypass the abandonment debt
# (and refund hint costs), and its help/example ignore extra words.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = words_of(raw)
    first = normalize_head(Commands.arg(words, 0))
    if List.is_empty(words) {
        malformed(model, "Type a command, like screen 1280 720 15.60 50 or challenge. Nothing changed.")
    } else if Str.contains(raw, "\n") or Str.contains(raw, "\r") or List.len(Str.to_utf8(raw)) > 160 {
        malformed(model, "Use one command of at most 160 bytes. Nothing changed.")
    } else if first == "reset" or first == "help" or first == "example" {
        run_words(model, words)
    } else {
        Commands.dispatch(model, raw, 160, "The diagonal is the visible panel, not the bezel. Scaling changes the pixel grid, not the panel size. ${help} ${challenge_help} ${workspace_help}", { reset: init, example, apply: run_words })
    }
}

words_of : Str -> List(Str)
words_of = |raw| List.keep_if(List.join(List.map(Str.split_on(raw, " "), |part| Str.split_on(part, "\t"))), |word| word != "")

lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

# Buttons send "[Challenge]"-style labels; the text box and Quake
# terminal send bare words. Strip one surrounding bracket pair and fold
# case so every surface drives the same commands; mangled brackets like
# "[[hint]]" or "c[h]allenge" stay junk and error out.
normalize_head : Str -> Str
normalize_head = |word| {
    lowered = lower_ascii(word)
    bytes = Str.to_utf8(lowered)
    if List.len(bytes) > 2 and List.get(bytes, 0) == Ok(91) and List.get(bytes, List.len(bytes) - 1) == Ok(93) {
        Str.from_utf8_lossy(List.sublist(bytes, { start: 1, len: List.len(bytes) - 2 }))
    } else {
        lowered
    }
}

locked_message = "Calculator and workspace are locked for the whole live set, so they cannot answer this or the next round for you. Answer, hint, next, or quit; nothing changed."

malformed : Model, Str -> Model
malformed = |model, text| { ..model, ok: Bool.False, message: "ERROR: ${text}" }

workspace_verb : Str -> Bool
workspace_verb = |verb| List.contains(["preset", "presets", "history", "pin", "compare", "undo", "redo", "export"], verb)

# Canonicalise the verb (and a workspace sub-verb) so buttons, the text
# box and the terminal agree in any case; preset names keep their case.
canonical_words : List(Str), Str -> List(Str)
canonical_words = |words, verb| {
    rest = List.drop_first(words, 1)
    if List.contains(["preset", "history", "pin", "export"], verb) and List.len(rest) > 0 {
        List.concat([verb, lower_ascii(Commands.arg(rest, 0))], List.drop_first(rest, 1))
    } else {
        List.concat([verb], rest)
    }
}

run_words : Model, List(Str) -> Model
run_words = |model, words| {
    verb = normalize_head(Commands.arg(words, 0))
    count = List.len(words)
    canon = canonical_words(words, verb)
    if verb == "challenge" {
        if count != 1 { malformed(model, "Challenge takes no extra words: type challenge alone. No penalty; nothing changed.") } else { start_challenge(model) }
    } else if verb == "next" {
        if count != 1 { malformed(model, "Next takes no extra words: type next alone. No penalty; nothing changed.") } else { next_round(model) }
    } else if verb == "hint" {
        if count != 1 { malformed(model, "Hint takes no extra words: type hint alone. No penalty; nothing changed.") } else { take_hint(model) }
    } else if verb == "answer" {
        take_answer(model, canon)
    } else if verb == "example" {
        if count != 1 { malformed(model, "Example takes no extra words: type example alone. No penalty; nothing changed.") } else { example(model) }
    } else if verb == "help" {
        if count != 1 {
            malformed(model, "Help takes no extra words: type help alone. No penalty; nothing changed.")
        } else {
            { ..model, ok: Bool.True, message: "${help} ${challenge_help} ${workspace_help}" }
        }
    } else if verb == "quit" {
        if count != 1 { malformed(model, "Quit takes no extra words: type quit alone. No penalty; nothing changed.") } else { quit_challenge(model) }
    } else if verb == "reset" {
        if count != 1 { malformed(model, "Reset takes no extra words: type reset alone. No penalty; nothing changed.") } else { reset_model(model) }
    } else if (Portions.is_valid(Portions.amount(verb, 0)) and Portions.amount(verb, 0) > 0) or verb == "0" {
        if model.phase == 1 and count == 1 {
            take_answer(model, ["answer", verb])
        } else if model.phase == 1 {
            malformed(model, "Answer with one exact whole number alone, e.g. answer 1234. No penalty; tries unchanged.")
        } else {
            malformed(model, "No live round for that answer. Type challenge to start, or next after a decided round.")
        }
    } else if verb == "screen" {
        apply(model, canon)
    } else if workspace_verb(verb) {
        if model.phase == 1 or model.phase == 2 {
            malformed(model, locked_message)
        } else {
            match apply_workspace(model, canon) {
                Handled(next) => if next.ok or Str.starts_with(next.message, "ERROR") { next } else { { ..next, message: "ERROR: ${next.message}" } }
                NotWorkspace => malformed(model, workspace_help)
            }
        }
    } else {
        malformed(model, "Unknown command. ${buttons_line(model)} Type help for commands. No penalty; nothing changed.")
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
    bank : U64,
    seed : U64,
    hinted : U64,
    debt : U64,
    attempt : U64,
}

title = "Screen DPI and Aspect Ratio"
app_id = "screen-dpi-aspect"
help = "Enter screen WIDTH HEIGHT DIAGONAL [SCALE]. Try screen 1280 720 15.60 50."
challenge_help = "Challenge: challenge starts 6 exact-answer rounds (order rotates with the seed, questions shift every attempt; 3 tries each, 100/60/30 by try plus 10 per streak); reach the 400 goal to WIN. Hint costs 15, once per round, needs the points in hand, and caps the grade at B. Calculator and workspace lock for the whole live set. next advances after a decided round; after the finish a WIN banks a harder set and a LOSE eases into a fresh one. quit/reset abandoning a live set costs 25 debt plus hint costs, repaid from future winnings; debt survives reset, quit and restore. Buttons show only valid actions; commands are case-insensitive; junk is an ERROR and changes nothing."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |seed| { px: 0, py: 0, diagonal: 0, scale: 100, message: help, ok: Bool.True, workspace: empty_workspace, round: 0, phase: 0, score: 0, streak: 0, wins: 0, losses: 0, tries: 0, hints: 0, bank: 0, seed: seed % 6, hinted: 0, debt: 0, attempt: 0 }

example : Model -> Model
example = |model| if model.phase == 1 or model.phase == 2 { malformed(model, locked_message) } else { apply(model, ["screen", "1280", "720", "15.60", "50"]) }

apply : Model, List(Str) -> Model
apply = |model, words| {
    count = List.len(words)
    px = Portions.amount(Commands.arg(words, 1), 0)
    py = Portions.amount(Commands.arg(words, 2), 0)
    diagonal = Portions.amount(Commands.arg(words, 3), 2)
    scale = if count == 4 { 100 } else { Portions.amount(Commands.arg(words, 4), 0) }
    if model.phase == 1 or model.phase == 2 {
        malformed(model, locked_message)
    } else if Commands.arg(words, 0) != "screen" or (count != 4 and count != 5) {
        { ..model, ok: Bool.False, message: "ERROR: ${help}" }
    } else if px < 1 or px > 16384 or py < 1 or py > 16384 {
        { ..model, ok: Bool.False, message: "ERROR: Width and height must be 1 to 16384 whole pixels. Nothing changed." }
    } else if diagonal < 1 or diagonal > 100000 {
        { ..model, ok: Bool.False, message: "ERROR: Use a diagonal of 0.01 to 1000.00 inches, at up to two decimals. Nothing changed." }
    } else if scale < 1 or scale > 400 {
        { ..model, ok: Bool.False, message: "ERROR: Use a whole-number scale from 1 to 400 percent. Nothing changed." }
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

# A calculation made before the challenge must not answer a live round.
display_lines : Model -> List(Str)
display_lines = |m| if m.phase == 1 or m.phase == 2 { ["Calculator locked during a live set."] } else { lines(m) }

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
            (Empty, Empty) => { ..model, ok: Bool.False, message: "ERROR: Nothing pinned. Use pin a and pin b to compare two calculations." }
            _ => { ..model, ok: Bool.False, message: "ERROR: ${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
        }
    }
}

# ch4 adds debt, attempt and a tamper-evident checksum over the header
# numbers and the wrapped plain snapshot. Idle debt-free seed-0 state is
# still the plain legacy snapshot, byte-identical; ch1/ch2/ch3 saves
# still restore (as debt-free attempt 0, inherent to legacy saves).
snapshot : Model -> Str
snapshot = |m| {
    plain = plain_snapshot(m)
    if m.round == 0 and m.seed == 0 and m.debt == 0 and m.attempt == 0 {
        plain
    } else {
        nums = [m.round, m.phase, m.score, m.streak, m.wins, m.losses, m.tries, m.hints, m.bank, m.seed, m.hinted, m.debt, m.attempt]
        header = Str.join_with(List.map(nums, |n| n.to_str()), " ")
        "ch4\n${header} ${checksum(nums, plain).to_str()}\n${plain}"
    }
}

checksum : List(U64), Str -> U64
checksum = |nums, plain| {
    mixed = List.fold_with_index(nums, 5381, |acc, n, i| (acc * 33 + n * (i + 7) + 11) % 1000000007)
    List.fold(Str.to_utf8(plain), mixed, |acc, b| (acc * 33 + b.to_u64()) % 1000000007)
}

# The checksum runs to ten digits, but Portions.amount caps the whole
# part at six digits and returns its invalid sentinel above that, so
# routing the seal through it rejected every genuine ch4 snapshot.
# Parse the seal digit by digit instead; anything malformed or above
# the checksum range yields a sentinel no genuine checksum can equal.
parse_checksum : Str -> U64
parse_checksum = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 10 {
        1000000007
    } else {
        value = List.fold(bytes, 0, |acc, b| if b >= 48 and b <= 57 { acc * 10 + (b - 48).to_u64() } else { 1000000007 })
        if value > 1000000006 { 1000000007 } else { value }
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

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "ch1\n") or Str.starts_with(text, "ch2\n") or Str.starts_with(text, "ch3\n") or Str.starts_with(text, "ch4\n") {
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

# --- Challenge game: six exact-answer rounds computed by the tool's ---
# --- own density/dimension/scale maths; next banks a harder set.     ---
# phase: 0 off, 1 answering, 2 round decided, 3 finished.
# bank: 0 first campaign, 1+ banked harder sets (goal and hint cost rise).
# seed rotates the round order; hinted caps the hint at once per round.

ppi_x10 : U64, U64, U64 -> U64
ppi_x10 = |px, py, diagonal| density(px * px + py * py, diagonal)

scaled_ppi_x10 : U64, U64, U64, U64 -> U64
scaled_ppi_x10 = |px, py, diagonal, scale| {
    sx = bounded_scale(px, scale)
    sy = bounded_scale(py, scale)
    density(sx * sx + sy * sy, diagonal)
}

goal_score : Model -> U64
goal_score = |m| 400 + m.bank * 700

hint_cost : Model -> U64
hint_cost = |m| 15 + m.bank * 15

info_for : Model -> { goal : Str, answer : U64, hint_text : Str }
info_for = |m| if m.round == 0 { round_info_attempt(m.bank, 1, m.attempt) } else { round_info_attempt(m.bank, (m.round - 1 + m.seed) % 6 + 1, m.attempt) }

# Abandonment/replay debt is capped, survives reset/quit/restore, and is
# repaid out of future winnings before the score rises.
debt_cap = 300
capped_debt : U64 -> U64
capped_debt = |debt| if debt > debt_cap { debt_cap } else { debt }

# Hint knowledge is never refunded: leaving a set that used hints (by
# quit, reset, replay or an easing restart) re-bills their cost as debt.
hint_debt_of : Model -> U64
hint_debt_of = |m| m.hints * hint_cost(m)

hint_available : Model -> Bool
hint_available = |m| m.phase == 1 and m.hinted == 0 and m.score >= hint_cost(m)

# Only actions valid right now are declared; each label typed verbatim
# (brackets included) drives the same command as the bare word.
buttons_line : Model -> Str
buttons_line = |m| {
    if m.phase == 0 {
        "Buttons: [Challenge] [Example] [Help] [Reset]"
    } else if m.phase == 1 {
        if hint_available(m) { "Buttons: [Hint] [Quit] [Help] [Reset]" } else { "Buttons: [Quit] [Help] [Reset]" }
    } else if m.phase == 2 {
        "Buttons: [Next] [Quit] [Help] [Reset]"
    } else {
        "Buttons: [Next] [Challenge] [Example] [Help] [Reset]"
    }
}

round_info : U64, U64 -> { goal : Str, answer : U64, hint_text : Str }
round_info = |bank, round| {
    if bank == 0 {
        if round == 1 {
            { goal: "1920x1080 on 24in: PPI x10?", answer: ppi_x10(1920, 1080, 2400), hint_text: "Diagonal pixels = sqrt(width^2 + height^2); divide by the diagonal inches, x10, round to nearest." }
        } else if round == 2 {
            { goal: "3840px wide at 50% scale: scaled width?", answer: bounded_scale(3840, 50), hint_text: "Scaled width = width x scale / 100, rounded to the nearest pixel." }
        } else if round == 3 {
            { goal: "3840x2160 on 32in: PPI x10?", answer: ppi_x10(3840, 2160, 3200), hint_text: "Diagonal pixels = sqrt(width^2 + height^2); divide by the diagonal inches, x10, round to nearest." }
        } else if round == 4 {
            { goal: "1920x1080 24in: width in hundredths of an inch?", answer: dimension(1920, 2400, 1920 * 1920 + 1080 * 1080), hint_text: "Width hundredths = diagonal hundredths x width / diagonal pixels, rounded to nearest." }
        } else if round == 5 {
            { goal: "5120x2880 on 27in: PPI x10?", answer: ppi_x10(5120, 2880, 2700), hint_text: "Diagonal pixels = sqrt(width^2 + height^2); divide by the diagonal inches, x10, round to nearest." }
        } else {
            { goal: "2560x1440 27in at 150%: scaled PPI x10?", answer: scaled_ppi_x10(2560, 1440, 2700, 150), hint_text: "Scale both sides first, then diagonal pixels over diagonal inches, x10, round to nearest." }
        }
    } else if round == 1 {
        { goal: "3440x1440 on 34in: PPI x10?", answer: ppi_x10(3440, 1440, 3400), hint_text: "Diagonal pixels = sqrt(width^2 + height^2); divide by the diagonal inches, x10, round to nearest." }
    } else if round == 2 {
        { goal: "2560x1080 29in: height in hundredths of an inch?", answer: dimension(1080, 2900, 2560 * 2560 + 1080 * 1080), hint_text: "Height hundredths = diagonal hundredths x height / diagonal pixels, rounded to nearest." }
    } else if round == 3 {
        { goal: "1920px wide at 125% scale: scaled width?", answer: bounded_scale(1920, 125), hint_text: "Scaled width = width x scale / 100, rounded to the nearest pixel." }
    } else if round == 4 {
        { goal: "6016x3384 on 32in: PPI x10?", answer: ppi_x10(6016, 3384, 3200), hint_text: "Diagonal pixels = sqrt(width^2 + height^2); divide by the diagonal inches, x10, round to nearest." }
    } else if round == 5 {
        { goal: "3840x1600 38in: width in hundredths of an inch?", answer: dimension(3840, 3800, 3840 * 3840 + 1600 * 1600), hint_text: "Width hundredths = diagonal hundredths x width / diagonal pixels, rounded to nearest." }
    } else {
        { goal: "5120x2160 49in at 200%: scaled PPI x10?", answer: scaled_ppi_x10(5120, 2160, 4900, 200), hint_text: "Scale both sides first, then diagonal pixels over diagonal inches, x10, round to nearest." }
    }
}

# Attempt 0 (and banked set 1) keep the legacy questions byte-for-byte.
# Every later attempt, and every banked set past the first, shifts the
# panel parameters so a memorised answer tape stops working; answers
# are still computed by the calculator's own maths.
ppi_round : U64, U64, U64, U64 -> { goal : Str, answer : U64, hint_text : Str }
ppi_round = |px, py, diagonal, v| {
    shifted = diagonal + v * 137
    { goal: "${px.to_str()}x${py.to_str()} on ${fixed(shifted, 100)}in: PPI x10?", answer: ppi_x10(px, py, shifted), hint_text: "Diagonal pixels = sqrt(width^2 + height^2); divide by the diagonal inches, x10, round to nearest." }
}

dim_round : U64, U64, U64, U64, Str, U64 -> { goal : Str, answer : U64, hint_text : Str }
dim_round = |px, py, diagonal, v, side, component| {
    shifted = diagonal + v * 149
    { goal: "${px.to_str()}x${py.to_str()} ${fixed(shifted, 100)}in: ${side} in hundredths of an inch?", answer: dimension(component, shifted, px * px + py * py), hint_text: "${side} hundredths = diagonal hundredths x ${side} pixels / diagonal pixels, rounded to nearest." }
}

scaled_width_round : U64, U64, U64 -> { goal : Str, answer : U64, hint_text : Str }
scaled_width_round = |px, scale, v| {
    shifted_px = px + v * 160
    shifted_scale = scale + v * 7
    { goal: "${shifted_px.to_str()}px wide at ${shifted_scale.to_str()}% scale: scaled width?", answer: bounded_scale(shifted_px, shifted_scale), hint_text: "Scaled width = width x scale / 100, rounded to the nearest pixel." }
}

scaled_ppi_round : U64, U64, U64, U64, U64 -> { goal : Str, answer : U64, hint_text : Str }
scaled_ppi_round = |px, py, diagonal, scale, v| {
    shifted = diagonal + v * 131
    shifted_scale = scale + v * 11
    { goal: "${px.to_str()}x${py.to_str()} ${fixed(shifted, 100)}in at ${shifted_scale.to_str()}%: scaled PPI x10?", answer: scaled_ppi_x10(px, py, shifted, shifted_scale), hint_text: "Scale both sides first, then diagonal pixels over diagonal inches, x10, round to nearest." }
}

round_info_attempt : U64, U64, U64 -> { goal : Str, answer : U64, hint_text : Str }
round_info_attempt = |bank, round, attempt| {
    raw_v = attempt + (if bank >= 2 { bank - 1 } else { 0 })
    if raw_v == 0 {
        round_info(bank, round)
    } else {
        v = (raw_v - 1) % 40 + 1
        if bank == 0 {
            if round == 1 { ppi_round(1920, 1080, 2400, v) }
            else if round == 2 { scaled_width_round(3840, 50, v) }
            else if round == 3 { ppi_round(3840, 2160, 3200, v) }
            else if round == 4 { dim_round(1920, 1080, 2400, v, "width", 1920) }
            else if round == 5 { ppi_round(5120, 2880, 2700, v) }
            else { scaled_ppi_round(2560, 1440, 2700, 150, v) }
        } else {
            if round == 1 { ppi_round(3440, 1440, 3400, v) }
            else if round == 2 { dim_round(2560, 1080, 2900, v, "height", 1080) }
            else if round == 3 { scaled_width_round(1920, 125, v) }
            else if round == 4 { ppi_round(6016, 3384, 3200, v) }
            else if round == 5 { dim_round(3840, 1600, 3800, v, "width", 3840) }
            else { scaled_ppi_round(5120, 2160, 4900, 200, v) }
        }
    }
}

# S/A/B/C against the goal, D for a near miss, F for a collapse.
# Hints taken or debt still owed cap the grade at B.
grade : Model -> Str
grade = |m| {
    goal = goal_score(m)
    raw = if m.score >= goal + 300 { "S" } else if m.score >= goal + 200 { "A" } else if m.score >= goal + 100 { "B" } else if m.score >= goal { "C" } else if m.score * 2 >= goal { "D" } else { "F" }
    if (m.hints > 0 or m.debt > 0) and (raw == "S" or raw == "A") { "B" } else { raw }
}

verdict : Model -> Str
verdict = |m| if m.score >= goal_score(m) { "YOU WIN" } else { "YOU LOSE" }

set_label : Model -> Str
set_label = |m| if m.bank == 0 { "" } else { " (harder set ${m.bank.to_str()})" }

round_prompt : Model -> Str
round_prompt = |m| {
    hint_note = if m.hinted == 1 { "Hint used." } else if m.score >= hint_cost(m) { "Hint -${hint_cost(m).to_str()} once." } else { "Hint needs ${hint_cost(m).to_str()} pts." }
    debt_note = if m.debt > 0 { " Debt ${m.debt.to_str()} repaid from winnings first." } else { "" }
    "Round ${m.round.to_str()}/6${set_label(m)}: ${info_for(m).goal} Answer exactly with answer N. Tries: ${m.tries.to_str()}/3. ${hint_note} Goal: ${goal_score(m).to_str()} pts.${debt_note}"
}

finish_message : Model -> Str
finish_message = |m| if m.score >= goal_score(m) { "${verdict(m)}! Challenge complete: score ${m.score.to_str()}/${goal_score(m).to_str()} goal, grade ${grade(m)}, wins ${m.wins.to_str()}, losses ${m.losses.to_str()}. Press Next to bank ${m.score.to_str()} into a harder set (win escalates), or challenge to replay fresh questions." } else { "${verdict(m)}! Challenge complete: score ${m.score.to_str()}/${goal_score(m).to_str()} goal, grade ${grade(m)}, wins ${m.wins.to_str()}, losses ${m.losses.to_str()}. Press Next to ease into a fresh set at the base goal (loss eases), or challenge to replay fresh questions." }

status_message : Model -> Str
status_message = |m| {
    if m.phase == 0 {
        help
    } else if m.phase == 1 {
        round_prompt(m)
    } else if m.phase == 3 {
        finish_message(m)
    } else {
        "Round ${m.round.to_str()} decided. Score ${m.score.to_str()}/${goal_score(m).to_str()} goal. Press Next."
    }
}

start_challenge : Model -> Model
start_challenge = |model| {
    if model.phase == 1 or model.phase == 2 {
        malformed(model, "A challenge set is already live (round ${model.round.to_str()}/6, score ${model.score.to_str()}). Finish it, or quit/reset to abandon it at a debt; restarting cannot erase losses.")
    } else {
        # Replay after a finish deals shifted questions and re-bills any
        # hint costs as debt; a first start from idle keeps attempt 0.
        replay = model.phase == 3
        started = { ..model, round: 1, phase: 1, score: 0, streak: 0, wins: 0, losses: 0, tries: 3, hints: 0, bank: 0, hinted: 0, debt: capped_debt(model.debt + (if replay { hint_debt_of(model) } else { 0 })), attempt: if replay { model.attempt + 1 } else { model.attempt }, ok: Bool.True, message: "" }
        { ..started, message: "Challenge started! Reach ${goal_score(started).to_str()} pts to WIN. ${round_prompt(started)}" }
    }
}

next_round : Model -> Model
next_round = |model| {
    if model.phase == 0 {
        malformed(model, "No set to advance. Type challenge to start; next is only valid after a decided round or a finish.")
    } else if model.phase == 1 {
        malformed(model, "WARNING: round ${model.round.to_str()} is live with ${model.tries.to_str()} tries left. Answer first, or hint (-${hint_cost(model).to_str()}), or quit at a debt.")
    } else if model.phase == 3 and model.score >= goal_score(model) {
        # Win escalates: bank the score into a harder set.
        banked = { ..model, round: 1, phase: 1, tries: 3, bank: model.bank + 1, hinted: 0, ok: Bool.True, message: "" }
        { ..banked, message: "Banked ${banked.score.to_str()} pts into harder set ${banked.bank.to_str()} (goal ${goal_score(banked).to_str()}, hints -${hint_cost(banked).to_str()}). ${round_prompt(banked)}" }
    } else if model.phase == 3 {
        # Loss eases: a fresh set at the base goal with shifted
        # questions, instead of banking a losing score into a goal
        # that six more rounds could not reach. Hint costs stay owed.
        eased = { ..model, round: 1, phase: 1, score: 0, streak: 0, wins: 0, losses: 0, tries: 3, hints: 0, bank: 0, hinted: 0, debt: capped_debt(model.debt + hint_debt_of(model)), attempt: model.attempt + 1, ok: Bool.True, message: "" }
        { ..eased, message: "Loss eases: fresh set at the ${goal_score(eased).to_str()} goal with shifted questions. ${round_prompt(eased)}" }
    } else {
        advanced = { ..model, round: model.round + 1, phase: 1, tries: 3, hinted: 0, ok: Bool.True, message: "" }
        { ..advanced, message: "Escalating! ${round_prompt(advanced)}" }
    }
}

# Quitting a live set is a forfeit: 25 debt plus re-billed hint costs,
# and the next attempt deals shifted questions. The calculator and
# workspace survive; the debt survives quit, reset and restore.
quit_challenge : Model -> Model
quit_challenge = |model| {
    if model.phase != 1 and model.phase != 2 {
        malformed(model, "No live set to quit. Type challenge to start one.")
    } else {
        owed = capped_debt(model.debt + 25 + hint_debt_of(model))
        quit = { ..model, round: 0, phase: 0, score: 0, streak: 0, wins: 0, losses: 0, tries: 0, hints: 0, bank: 0, hinted: 0, debt: owed, attempt: model.attempt + 1, ok: Bool.True, message: "" }
        { ..quit, message: "DANGER: set forfeited. Debt ${owed.to_str()} (25 forfeit plus hint costs) is repaid from future winnings, and the next attempt deals shifted questions. Type challenge to try again." }
    }
}

# Reset clears the calculator and workspace, but never the lineage:
# seed, attempt and debt survive, and abandoning a live set by reset
# costs the same forfeit as quit. A pristine idle reset is byte-identical
# to before (empty snapshot).
reset_model : Model -> Model
reset_model = |model| {
    if model.phase == 0 and model.seed == 0 and model.debt == 0 and model.attempt == 0 {
        init(0)
    } else {
        forfeit = if model.phase == 1 or model.phase == 2 { 25 } else { 0 }
        rebill = if model.phase == 0 { 0 } else { hint_debt_of(model) }
        owed = capped_debt(model.debt + forfeit + rebill)
        base = init(model.seed)
        cleared = { ..base, debt: owed, attempt: if model.phase == 0 { model.attempt } else { model.attempt + 1 } }
        if owed > 0 {
            { ..cleared, message: "Reset. Debt ${owed.to_str()} survives and is repaid from future winnings; the next attempt deals shifted questions. ${help}" }
        } else {
            cleared
        }
    }
}

take_hint : Model -> Model
take_hint = |model| {
    cost = hint_cost(model)
    if model.phase == 2 {
        malformed(model, "No hint between rounds. Press Next, then hint during the live round.")
    } else if model.phase == 3 {
        malformed(model, "Challenge finished. Press Next to escalate or ease, or challenge to replay.")
    } else if model.phase != 1 {
        malformed(model, "No live round for a hint. Type challenge to start.")
    } else if model.hinted == 1 {
        malformed(model, "Hint already used this round: once per round, no refunds. Tries: ${model.tries.to_str()}/3.")
    } else if model.score < cost {
        malformed(model, "Hint needs ${cost.to_str()} pts and you have ${model.score.to_str()}; hints are never free. Answer to earn points first. No penalty.")
    } else {
        hinted_model = { ..model, score: RocNum.sub_floor(model.score, cost), hints: model.hints + 1, hinted: 1, ok: Bool.True, message: "" }
        { ..hinted_model, message: "Hint (-${cost.to_str()}, score ${hinted_model.score.to_str()}): ${info_for(model).hint_text}" }
    }
}

take_answer : Model, List(Str) -> Model
take_answer = |model, words| {
    guess = Portions.amount(Commands.arg(words, 1), 0)
    info = info_for(model)
    if model.phase != 1 {
        text = if model.phase == 2 { "Round already decided. Press Next to advance; answering again cannot change it." } else if model.phase == 3 { "Challenge finished. Press Next to escalate or ease, or challenge to replay." } else { "No live round. Type challenge to start." }
        malformed(model, text)
    } else if List.len(words) != 2 or guess == 0 or !Portions.is_valid(guess) {
        { ..model, ok: Bool.False, message: "ERROR: Answer with one exact whole number, e.g. answer 1234. No penalty; tries unchanged." }
    } else if guess == info.answer {
        base = if model.tries >= 3 { 100 } else if model.tries == 2 { 60 } else { 30 }
        bonus = model.streak * 10
        gain = base + bonus
        paid = if model.debt < gain { model.debt } else { gain }
        won = { ..model, score: model.score + gain - paid, debt: model.debt - paid, streak: model.streak + 1, wins: model.wins + 1, phase: if model.round >= 6 { 3 } else { 2 }, ok: Bool.True, message: "" }
        debt_note = if paid > 0 { " ${paid.to_str()} repaid debt (${won.debt.to_str()} left)." } else { "" }
        if won.phase == 3 {
            { ..won, message: "Exact! +${gain.to_str()} points (${base.to_str()} + streak bonus ${bonus.to_str()}).${debt_note} ${finish_message(won)}" }
        } else {
            { ..won, message: "Exact! +${gain.to_str()} points (${base.to_str()} + streak bonus ${bonus.to_str()}).${debt_note} Score ${won.score.to_str()}/${goal_score(won).to_str()} goal. Press Next." }
        }
    } else if model.tries <= 1 {
        lost = { ..model, streak: 0, losses: model.losses + 1, tries: 0, phase: if model.round >= 6 { 3 } else { 2 }, ok: Bool.False, message: "" }
        if lost.phase == 3 {
            { ..lost, message: "DANGER: out of tries, round lost (exact answer ${info.answer.to_str()}). ${finish_message(lost)}" }
        } else {
            { ..lost, message: "DANGER: out of tries, round lost (exact answer ${info.answer.to_str()}). Score ${lost.score.to_str()}/${goal_score(lost).to_str()} goal. Press Next." }
        }
    } else {
        hurt = { ..model, streak: 0, tries: model.tries - 1, ok: Bool.False, message: "" }
        danger = if hurt.tries == 1 { "DANGER: last try - one more miss loses the round!" } else { "Danger grows." }
        { ..hurt, message: "WARNING: wrong, exact answers only. ${hurt.tries.to_str()} tries left. ${danger}" }
    }
}

# Generous upper bound on points still winnable in this set.
max_remaining : Model -> U64
max_remaining = |m| {
    rounds_left = if m.phase == 1 { 7 - m.round } else if m.phase == 2 { 6 - m.round } else { 0 }
    rounds_left * (100 + (m.streak + rounds_left) * 10)
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| {
    score_line = "SCORE: ${m.score.to_str()} | GOAL: ${goal_score(m).to_str()} | Streak: ${m.streak.to_str()} | Wins: ${m.wins.to_str()} Losses: ${m.losses.to_str()} | Tries: ${m.tries.to_str()}/3 | Debt: ${m.debt.to_str()}"
    goal_line = if m.phase == 0 {
        "GOAL: ${goal_score(m).to_str()} pts in 6 exact rounds of PPI, size and scale. Type challenge!"
    } else if m.phase == 1 {
        "GOAL round ${m.round.to_str()}/6${set_label(m)}: ${info_for(m).goal}"
    } else if m.phase == 3 {
        "GOAL complete: ${verdict(m)}, score ${m.score.to_str()}/${goal_score(m).to_str()}. ${if m.score >= goal_score(m) { "Next banks a harder set." } else { "Next eases into a fresh set." }}"
    } else {
        "GOAL round ${m.round.to_str()}/6 decided. Press Next to escalate."
    }
    danger_lines = List.concat(
        if m.phase == 1 and m.tries == 1 { ["DANGER: last try - one more miss loses the round!"] } else { [] },
        if (m.phase == 1 or m.phase == 2) and RocNum.sub_floor(m.score + max_remaining(m), m.debt) < goal_score(m) { ["DANGER: the ${goal_score(m).to_str()} goal is unreachable now; play for grade and streak."] } else { [] },
    )
    danger = if List.is_empty(danger_lines) {
        [if m.debt > 0 { "DANGER: debt ${m.debt.to_str()} is repaid from winnings before the score rises." } else { "DANGER: none right now - quit/reset forfeits cost 25 debt." }]
    } else {
        danger_lines
    }
    grade_line = "GRADE: ${grade(m)}${if m.phase == 3 { " final" } else { " so far" }} (S at ${(goal_score(m) + 300).to_str()}, C at ${goal_score(m).to_str()}; hints/debt cap B)"
    List.concat([score_line, goal_line], List.concat(List.concat(danger, [grade_line]), [buttons_line(m)]))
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
    # ch1 snapshots predate banked sets; ch1/ch2 predate seed/hinted;
    # ch1-ch3 predate debt/attempt/checksum. Legacy saves restore as
    # set 0 / seed 0 / no hint taken / debt-free attempt 0.
    is_ch3 = Str.starts_with(text, "ch3\n")
    is_ch4 = Str.starts_with(text, "ch4\n")
    bank = if Str.starts_with(text, "ch1\n") { 0 } else { Portions.amount(Commands.arg(nums, 8), 0) }
    seed = if is_ch3 or is_ch4 { Portions.amount(Commands.arg(nums, 9), 0) } else { 0 }
    hinted = if is_ch3 or is_ch4 { Portions.amount(Commands.arg(nums, 10), 0) } else { 0 }
    debt = if is_ch4 { Portions.amount(Commands.arg(nums, 11), 0) } else { 0 }
    attempt = if is_ch4 { Portions.amount(Commands.arg(nums, 12), 0) } else { 0 }
    plain = Str.join_with(List.drop_first(parts, 2), "\n")
    header_nums = [round, phase, score, streak, wins, losses, tries, hints, bank, seed, hinted, debt, attempt]
    seal_ok = !is_ch4 or (List.all(header_nums, |n| n <= 1000000)
        and parse_checksum(Commands.arg(nums, 13)) == checksum(header_nums, plain))
    count_ok = if is_ch4 { List.len(nums) == 14 } else if is_ch3 { List.len(nums) == 11 } else if Str.starts_with(text, "ch2\n") { List.len(nums) == 9 } else { List.len(nums) == 8 }
    bank_capped = if bank > 60 { 61 } else { bank }
    decided = if round == 0 { 0 } else { bank_capped * 6 + round - 1 + (if phase >= 2 { 1 } else { 0 }) }
    total_rounds = (bank_capped + 1) * 6
    max_score = 100 * total_rounds + 5 * total_rounds * (total_rounds - 1)
    # Forged snapshots must describe a reachable state: decided rounds
    # match wins+losses, score cannot exceed a perfect campaign, and
    # phase/round/tries/streak agree with the transitions that made them.
    valid = count_ok and seal_ok and bank <= 60 and seed <= 5 and hinted <= 1 and tries <= 3
        and hints <= 400 and wins <= 400 and losses <= 400 and streak <= wins
        and debt <= debt_cap and attempt <= 10000
        and score <= max_score
        and (if round == 0 {
            phase == 0 and score == 0 and streak == 0 and wins == 0 and losses == 0
                and tries == 0 and hints == 0 and bank == 0 and hinted == 0
        } else {
            round <= 6 and phase >= 1 and phase <= 3 and wins + losses == decided
                and (phase != 3 or round == 6) and (phase != 2 or round <= 5)
                and (phase != 1 or tries >= 1) and (tries > 0 or losses >= 1)
                and (phase != 1 or tries >= 3 or streak == 0)
                and (hinted == 0 or hints >= 1)
                and (!(is_ch3 or is_ch4) or hints <= bank * 6 + round)
        })
    if !valid {
        init(0)
    } else {
        base = restore_plain(plain)
        restored = { ..base, round, phase, score, streak, wins, losses, tries, hints, bank, seed, hinted, debt, attempt, ok: Bool.True, message: "" }
        if phase == 0 {
            { ..restored, ok: base.ok, message: base.message }
        } else {
            { ..restored, message: status_message(restored) }
        }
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

## Oracle: sqrt(1280^2 + 720^2) / 15.6 = 94.1413... PPI at 16:9.
## The example is deliberately not any challenge round's setup.
expect lines(example(init(0))) == [
    "Density: 94.1 PPI", "Aspect ratio: 16:9", "Physical size: 13.60 by 7.65 in",
    "At 50%: 640 by 360 px (47.1 PPI on this panel)",
]
## A 3-4-5 triangle is exact, including its portrait aspect.
expect lines(restore("screen 3 4 5")) == [
    "Density: 1.0 PPI", "Aspect ratio: 3:4", "Physical size: 3.00 by 4.00 in",
    "At 100%: 3 by 4 px (1.0 PPI on this panel)",
]
expect lines(init(0)) == [] and snapshot(init(0)) == ""
expect snapshot(restore("screen 16384 16384 1000.00 400")) == "screen 16384 16384 1000.00 400"
expect Commands.arg(lines(restore("screen 16384 16384 1000 400")), 3) == "At 400%: 65536 by 65536 px (92.7 PPI on this panel)"
expect List.all(["screen 0 1 1", "screen 1 16385 1", "screen 1.5 12 2", "screen 1 1 0", "screen 1 1 1000.01", "screen 1 1 2.123", "screen 1 1 2 0", "screen 1 1 2 401", "screen 1 nope 2", "screen 1 1"], |text| !restore(text).ok)
## Junk changes nothing; reset clears the calculation but keeps the
## seed lineage, so a seed-3 reset snapshots as init(3), not empty.
expect {
    m = example(init(3))
    rejected = update(m, 1, "screen not pixels")
    !rejected.ok and snapshot(rejected) == snapshot(m) and lines(rejected) == lines(m)
        and restore(snapshot(m)) == m and snapshot(update(m, 1, "reset")) == snapshot(init(3))
        and Str.contains(records(m), app_id) and Str.contains(stdio_view(m), title)
        and Str.contains(view(m), title) and wants(m) == "{}"
}

## Workspace oracles: presets, history ring, A/B compare, undo/redo, exports, ws1 snapshot, ASCII view.
expect snapshot(example(init(0))) == "screen 1280 720 15.60 50"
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
        Str.contains(cmp.message, "94.1 PPI") and Str.contains(cmp.message, "108.8 PPI") and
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
    restored = restore(snapshot(m5))
    Str.starts_with(snapshot(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}
expect {
    restore("ws1\nbad") == init(0) and
        restore("ws1\nstate\t%ZZ\ncaps\t32\t64\t1\nactive\t\t") == init(0) and
        restore("ws1\nstate\tscreen 0 1 1\ncaps\t32\t64\t1\nactive\t\t") == init(0) and
        restore("ws1\nstate\t\ncaps\t32\t64\t0\nactive\t\t") == init(0) and
        restore("bad data") == init(0)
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
expect Str.contains(Commands.arg(lines(restore("screen 3840 2160 32 100")), 0), "137.7 PPI")

## Challenge oracles: exact answers computed by the tool's own maths.
## Set 0 answers: 918 (91.8 PPI), 1920, 1377, 2092, 2176, 1632.
## Harder set answers: 1097, 1127, 2400, 2157, 3508, 2268.
expect round_info(0, 1).answer == 918 and round_info(0, 2).answer == 1920 and
    round_info(0, 3).answer == 1377 and round_info(0, 4).answer == 2092 and
    round_info(0, 5).answer == 2176 and round_info(0, 6).answer == 1632 and
    round_info(1, 1).answer == 1097 and round_info(1, 2).answer == 1127 and
    round_info(1, 3).answer == 2400 and round_info(1, 4).answer == 2157 and
    round_info(1, 5).answer == 3508 and round_info(1, 6).answer == 2268
expect {
    c = update(init(0), 1, "challenge")
    c.ok and c.round == 1 and c.phase == 1 and c.tries == 3 and
        Str.contains(c.message, "Round 1/6") and Str.contains(view(c), "Buttons: [Quit] [Help] [Reset]") and
        Str.contains(view(c), "SCORE: 0") and Str.contains(view(c), "GOAL: 400") and
        Str.contains(view(c), "DANGER:") and Str.contains(view(c), "GRADE:") and
        Str.contains(view(init(0)), "Buttons: [Challenge] [Example] [Help] [Reset]") and
        snapshot(init(0)) == "" and snapshot(example(init(0))) == "screen 1280 720 15.60 50"
}
## Buttons, shouting and the Quake terminal all drive the same commands.
expect {
    c1 = update(init(0), 1, "[Challenge]")
    c2 = update(c1, 1, "ANSWER 918")
    c3 = update(c2, 1, "[Next]")
    c4 = update(c3, 1, "HiNt")
    c5 = update(c4, 1, "1920")
    c2.ok and c2.score == 100 and c3.round == 2 and
        c4.ok and c4.score == 85 and Str.contains(c4.message, "Hint (-15") and
        c5.ok and c5.score == 195 and
        update(c5, 1, "[Reset]").debt == 40 and update(c5, 1, "HELP").ok
}
## 100/60/30 by try, plus 10 per prior streak; near misses do not count.
expect {
    c1 = update(update(init(0), 1, "challenge"), 1, "answer 917")
    c2 = update(c1, 1, "answer 918")
    c3 = update(update(c2, 1, "next"), 1, "answer 1")
    c4 = update(c3, 1, "answer 1")
    c5 = update(c4, 1, "answer 1920")
    !c1.ok and c1.tries == 2 and c2.ok and c2.score == 60 and c2.wins == 1 and
        Str.contains(c4.message, "DANGER: last try") and Str.contains(view(c4), "DANGER: last try") and
        c5.ok and c5.score == 90 and c5.streak == 1
}
expect {
    w1 = update(update(init(0), 1, "challenge"), 1, "answer 10")
    w2 = update(w1, 1, "answer 10")
    w3 = update(w2, 1, "answer 10")
    !w1.ok and Str.contains(w1.message, "WARNING") and w1.tries == 2 and
        !w3.ok and Str.contains(w3.message, "DANGER: out of tries") and w3.phase == 2 and
        w3.losses == 1 and w3.score == 0 and w3.tries == 0
}
expect {
    h1 = update(update(update(init(0), 1, "challenge"), 1, "answer 918"), 1, "next")
    h2 = update(h1, 1, "hint")
    h2.ok and h2.score == 85 and h2.hints == 1 and Str.contains(h2.message, "Hint (-15")
}
## Perfect campaign: 100+110+120+130+140+150 = 750, WIN grade S, then
## next banks 750 into the harder set (goal 1100, hints -30) and the
## harder set can be cleared too: +160+170+180+190+200+210 = 1860 total.
expect {
    s1 = update(init(0), 1, "challenge")
    s2 = update(s1, 1, "answer 918")
    s3 = update(update(s2, 1, "next"), 1, "answer 1920")
    s4 = update(update(s3, 1, "next"), 1, "answer 1377")
    s5 = update(update(s4, 1, "next"), 1, "answer 2092")
    s6 = update(update(s5, 1, "next"), 1, "answer 2176")
    s7 = update(update(s6, 1, "next"), 1, "answer 1632")
    s8 = update(s7, 1, "next")
    s9 = update(s8, 1, "hint")
    s7.ok and s7.phase == 3 and s7.wins == 6 and s7.score == 750 and
        Str.contains(s7.message, "YOU WIN") and Str.contains(s7.message, "grade S") and
        Str.contains(view(s7), "YOU WIN") and
        s8.bank == 1 and s8.round == 1 and s8.phase == 1 and s8.score == 750 and s8.streak == 6 and
        Str.contains(s8.message, "Banked 750") and Str.contains(s8.message, "goal 1100") and
        s9.score == 720 and Str.contains(s9.message, "Hint (-30")
}
expect {
    t1 = update(update(init(0), 1, "challenge"), 1, "answer 918")
    t2 = update(update(t1, 1, "next"), 1, "answer 1920")
    t3 = update(update(t2, 1, "next"), 1, "answer 1377")
    t4 = update(update(t3, 1, "next"), 1, "answer 2092")
    t5 = update(update(t4, 1, "next"), 1, "answer 2176")
    t6 = update(update(t5, 1, "next"), 1, "answer 1632")
    t7 = update(t6, 1, "next")
    t8 = update(t7, 1, "answer 1097")
    t9 = update(update(t8, 1, "next"), 1, "answer 1127")
    t10 = update(update(t9, 1, "next"), 1, "answer 2400")
    t11 = update(update(t10, 1, "next"), 1, "answer 2157")
    t12 = update(update(t11, 1, "next"), 1, "answer 3508")
    t13 = update(update(t12, 1, "next"), 1, "answer 2268")
    t13.ok and t13.phase == 3 and t13.wins == 12 and t13.score == 1860 and
        Str.contains(t13.message, "YOU WIN") and Str.contains(t13.message, "grade S")
}
## Eighteen misses lose every round: score 0, YOU LOSE, grade F.
expect {
    l1 = update(init(0), 1, "challenge")
    l2 = update(update(update(l1, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    l3 = update(update(update(update(l2, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    l4 = update(update(update(update(l3, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    l5 = update(update(update(update(l4, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    l6 = update(update(update(update(l5, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    l7 = update(update(update(update(l6, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    !l7.ok and l7.phase == 3 and l7.losses == 6 and l7.wins == 0 and l7.score == 0 and
        Str.contains(l7.message, "YOU LOSE") and Str.contains(l7.message, "grade F") and
        Str.contains(view(l7), "YOU LOSE") and is_ascii_78(stdio_view(l7))
}
expect {
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "answer 918")
    m3 = update(m2, 1, "next")
    m4 = update(m3, 1, "hint")
    restored = restore(snapshot(m4))
    Str.starts_with(snapshot(m4), "ch4\n") and snapshot(restored) == snapshot(m4) and
        restored.round == 2 and restored.score == 85 and restored.hints == 1 and restored.bank == 0 and restored.hinted == 1 and
        lines(restored) == lines(m4) and restored.workspace == m4.workspace
}
expect {
    legacy = restore("screen 1920 1080 24.00 50")
    old_ch = restore("ch1\n2 1 85 1 1 0 3 1\nscreen 1920 1080 24.00 50")
    legacy.round == 0 and snapshot(legacy) == "screen 1920 1080 24.00 50" and
        old_ch.round == 2 and old_ch.bank == 0 and old_ch.score == 85 and
        restore("ch1\n9 9 0 0 0 0 3 0\n") == init(0) and
        restore("ch2\n1 1 0 0 0 0 3 0 99\n") == init(0) and
        !update(init(0), 1, "answer 918").ok and
        !update(init(0), 1, "next").ok and update(init(0), 1, "next").phase == 0
}

## Buttons are state-aware and verbatim: only valid actions are declared,
## and each declared label typed exactly (brackets included) works.
expect {
    idle = init(0)
    ex = update(idle, 1, "[Example]")
    live = update(idle, 1, "[Challenge]")
    won = update(live, 1, "answer 918")
    rich = update(won, 1, "[Next]")
    ex.ok and snapshot(ex) == "screen 1280 720 15.60 50" and
        !Str.contains(view(live), "[Hint]") and !Str.contains(view(live), "[Next]") and
        Str.contains(view(won), "Buttons: [Next] [Quit] [Help] [Reset]") and
        Str.contains(view(rich), "Buttons: [Hint] [Quit] [Help] [Reset]") and
        update(rich, 1, "[Hint]").score == 85 and update(won, 1, "[Help]").ok
}
## Oracle locked mid-round: a pre-challenge calculation is masked, and
## screen/example/workspace (incl. undo) cannot answer or refund a round.
expect {
    pre = update(init(0), 1, "screen 1920 1080 24 100")
    live = update(pre, 1, "challenge")
    tries = List.map(["screen 1920 1080 24 100", "example", "[Example]", "preset save x", "presets", "history", "pin a", "compare", "undo", "redo", "export csv"], |cmd| update(live, 1, cmd))
    scored = update(update(live, 1, "answer 918"), 1, "next")
    blocked = update(scored, 1, "example")
    Str.contains(pre.message, "Estimated") and !Str.contains(view(live), "91.8") and
        Str.contains(view(live), "Calculator locked") and
        List.all(tries, |m| !m.ok and m.round == 1 and m.tries == 3 and m.score == 0) and
        !blocked.ok and blocked.round == 2 and blocked.score == 100
}
## Invalid, mistimed and extra-word input explains itself, costs nothing.
expect {
    live = update(init(0), 1, "challenge")
    bad = List.map(["hint extra", "next extra", "challenge extra", "reset extra", "help extra", "example extra", "answer", "answer 91.8", "answer 918 extra", "answer 0", "0", "918 extra", "bogus", "bogus words"], |cmd| update(live, 1, cmd))
    List.all(bad, |m| !m.ok and m.round == 1 and m.phase == 1 and m.tries == 3 and m.score == 0 and Str.starts_with(m.message, "ERROR")) and
        update(live, 1, "answer 918").score == 100 and
        !update(init(0), 1, "918").ok and !update(init(0), 1, "hint").ok
}
## Hint is capped once per round and never free at zero points; undo
## during a live round cannot refund it. Hint text gives method only.
expect {
    live = update(init(0), 1, "challenge")
    broke = update(live, 1, "hint")
    r2 = update(update(live, 1, "answer 918"), 1, "next")
    hinted = update(r2, 1, "hint")
    again = update(hinted, 1, "hint")
    undone = update(hinted, 1, "undo")
    won = update(hinted, 1, "answer 1920")
    r3 = update(won, 1, "next")
    !broke.ok and broke.score == 0 and broke.hints == 0 and Str.contains(broke.message, "never free") and
        hinted.score == 85 and hinted.hinted == 1 and !Str.contains(hinted.message, "1920") and
        !again.ok and again.score == 85 and again.hints == 1 and
        !undone.ok and undone.score == 85 and won.score == 195 and r3.hinted == 0
}
## Restart cannot erase a live set; next cannot skip a live round; reset
## abandons at a forfeit debt; replay deals shifted questions.
expect {
    live = update(update(init(0), 1, "challenge"), 1, "answer 1")
    restart = update(live, 1, "challenge")
    skip = update(live, 1, "next")
    s1 = update(init(0), 1, "challenge")
    s2 = update(update(s1, 1, "answer 918"), 1, "next")
    s3 = update(update(s2, 1, "answer 1920"), 1, "next")
    s4 = update(update(s3, 1, "answer 1377"), 1, "next")
    s5 = update(update(s4, 1, "answer 2092"), 1, "next")
    s6 = update(update(s5, 1, "answer 2176"), 1, "next")
    fin = update(s6, 1, "answer 1632")
    replay = update(fin, 1, "[Challenge]")
    !restart.ok and restart.tries == 2 and restart.losses == 0 and
        !skip.ok and skip.round == 1 and skip.tries == 2 and
        update(live, 1, "reset").debt == 25 and update(live, 1, "reset").attempt == 1 and
        Str.contains(view(fin), "Buttons: [Next] [Challenge] [Example] [Help] [Reset]") and
        replay.round == 1 and replay.score == 0 and replay.bank == 0 and replay.wins == 0 and
        replay.attempt == 1 and Str.contains(replay.message, "25.37in")
}
## Seed rotates the round order and survives snapshots, idle and live.
expect {
    rotated = update(init(1), 1, "challenge")
    won = update(rotated, 1, "answer 1920")
    restored = restore(snapshot(won))
    same = update(init(6), 1, "challenge")
    Str.contains(rotated.message, "3840px wide") and won.score == 100 and
        restored.seed == 1 and snapshot(restored) == snapshot(won) and
        restore(snapshot(init(3))) == init(3) and
        Str.contains(same.message, "1920x1080 on 24in")
}
## DANGER when the goal becomes unreachable: three lost rounds leave at
## most 100+110+120, short of 400, and the view says so.
expect {
    l1 = update(init(0), 1, "challenge")
    l2 = update(update(update(l1, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    l3 = update(update(update(update(l2, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    l4 = update(update(update(update(l3, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    r4 = update(l4, 1, "next")
    r4.round == 4 and r4.losses == 3 and Str.contains(view(r4), "DANGER: the 400 goal is unreachable")
}
## A scrappy WIN: 100+110+120, lose round 4, +100 in round 5, lose
## round 6 = 430, grade C.
expect {
    g1 = update(init(0), 1, "challenge")
    g2 = update(update(g1, 1, "answer 918"), 1, "next")
    g3 = update(update(g2, 1, "answer 1920"), 1, "next")
    g4 = update(update(g3, 1, "answer 1377"), 1, "next")
    g5 = update(update(update(g4, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    g6 = update(update(g5, 1, "next"), 1, "answer 2176")
    g7 = update(update(update(update(g6, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    g7.phase == 3 and g7.score == 430 and g7.wins == 4 and g7.losses == 2 and
        Str.contains(g7.message, "YOU WIN") and Str.contains(g7.message, "grade C")
}
## Case and brackets canonicalise on every surface, workspace included;
## preset names keep their case.
expect {
    m1 = update(init(0), 1, "SCREEN 1280 720 15.60 50")
    m2 = update(m1, 1, "PrEsEt SaVe Desk")
    m3 = update(m2, 1, "PRESETS")
    m4 = update(m2, 1, "PIN A")
    m5 = update(m2, 1, "EXPORT CSV")
    m6 = update(m2, 1, "[History]")
    m1.ok and snapshot(m1) == "screen 1280 720 15.60 50" and m2.ok and
        m3.ok and Str.contains(m3.message, "Desk") and m4.ok and m5.ok and m6.ok
}
## Legacy ch2 restores; forged ch3 states are rejected outright.
expect {
    old2 = restore("ch2\n2 1 85 1 1 0 3 1 0\nscreen 1280 720 15.60 50")
    old2.round == 2 and old2.score == 85 and old2.seed == 0 and old2.hinted == 0 and
        restore("ch3\n1 3 750 6 6 0 3 0 0 0 0\n") == init(0) and
        restore("ch3\n6 3 9999 6 6 0 3 0 0 0 0\n") == init(0) and
        restore("ch3\n2 1 100 1 0 0 3 0 0 0 0\n") == init(0) and
        restore("ch3\n1 1 0 0 0 0 3 0 0 9 0\n") == init(0) and
        restore("ch3\n1 1 0 0 0 0 2 0 0 0 1\n") == init(0)
}
## No answer leaks in the idle view, help, or a live round's view.
expect {
    live = update(init(0), 1, "challenge")
    helped = update(live, 1, "help")
    !Str.contains(view(init(0)), "918") and !Str.contains(view(live), "91.8") and
        !Str.contains(view(live), "918") and !Str.contains(helped.message, "918") and
        !Str.contains(help, "1920")
}

## Quit/reset forfeit debt (25 + re-billed hint costs) survives quit,
## reset and restore, is repaid from winnings, and the next attempt
## deals shifted questions (1920x1080 on 25.37in = 868, not 918).
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer 918")
    r2 = update(update(r1, 1, "next"), 1, "hint")
    quit = update(r2, 1, "[Quit]")
    restored = restore(snapshot(quit))
    reset = update(restored, 1, "reset")
    again = update(reset, 1, "challenge")
    repaid = update(again, 1, "answer 868")
    r2.score == 85 and quit.phase == 0 and quit.debt == 40 and quit.attempt == 1 and
        restored.debt == 40 and restored.attempt == 1 and
        reset.debt == 40 and reset.attempt == 1 and snapshot(reset) != "" and
        Str.contains(again.message, "25.37in") and !update(again, 1, "answer 918").ok and
        repaid.ok and repaid.score == 60 and repaid.debt == 0 and
        Str.contains(repaid.message, "repaid debt")
}
## Loss eases: next after a LOSE starts a fresh base-goal set with
## shifted questions instead of banking into an unreachable 1100 goal.
expect {
    l1 = update(init(0), 1, "challenge")
    l2 = update(update(update(l1, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    l3 = update(update(update(update(l2, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    l4 = update(update(update(update(l3, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    l5 = update(update(update(update(l4, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    l6 = update(update(update(update(l5, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    l7 = update(update(update(update(l6, 1, "next"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    eased = update(l7, 1, "[Next]")
    l7.phase == 3 and eased.bank == 0 and eased.score == 0 and eased.attempt == 1 and
        Str.contains(eased.message, "Loss eases") and Str.contains(eased.message, "400 goal") and
        Str.contains(view(eased), "GOAL: 400")
}
## The calculator/workspace oracle stays locked between rounds too, so
## it cannot pre-answer the next round; it unlocks after the finish.
expect {
    pre = update(init(0), 1, "screen 1920 1080 24 100")
    won = update(update(pre, 1, "challenge"), 1, "answer 918")
    tries = List.map(["screen 2560 1440 27 150", "example", "presets", "history", "undo", "export csv"], |cmd| update(won, 1, cmd))
    won.phase == 2 and List.all(tries, |m| !m.ok and m.score == 100 and m.round == 1) and
        Str.contains(view(won), "Calculator locked") and !Str.contains(view(won), "91.8") and
        Str.contains(view(won), "Buttons: [Next] [Quit] [Help] [Reset]")
}
## Junk is an ERROR with zero state change, including the dispatch
## bypasses (exact reset/help/example, empty, multiline, over-long),
## mangled brackets and undeclared aliases.
expect {
    live = update(init(0), 1, "challenge")
    bad = List.map(["", "reset extra", "help extra", "example extra", "quit extra", "[[hint]]", "c[h]allenge", "play", "start", "next", "answer 918\nanswer 1920"], |cmd| update(live, 1, cmd))
    long = update(live, 1, Str.repeat("x", 161))
    List.all(bad, |m| !m.ok and snapshot(m) == snapshot(live) and Str.starts_with(m.message, "ERROR")) and
        !long.ok and snapshot(long) == snapshot(live) and
        update(live, 1, "reset").debt == 25 and update(live, 1, "[Quit]").debt == 25
}
## Attempt and later banked sets shift the questions; legacy attempt 0
## and banked set 1 keep their exact answers.
expect round_info_attempt(0, 1, 0).answer == 918 and round_info_attempt(0, 1, 1).answer == 868 and
    round_info_attempt(1, 1, 0).answer == 1097 and round_info_attempt(2, 1, 0).answer == 1054 and
    round_info_attempt(0, 2, 1).answer != 1920 and round_info_attempt(0, 6, 2).answer != 1632
## A hint caps the grade at B even on a near-perfect 735-point win, and
## the SCORE/GOAL/DANGER/GRADE lines are always on show.
expect {
    h1 = update(update(init(0), 1, "challenge"), 1, "answer 918")
    h2 = update(update(update(h1, 1, "next"), 1, "hint"), 1, "answer 1920")
    h3 = update(update(h2, 1, "next"), 1, "answer 1377")
    h4 = update(update(h3, 1, "next"), 1, "answer 2092")
    h5 = update(update(h4, 1, "next"), 1, "answer 2176")
    h6 = update(update(h5, 1, "next"), 1, "answer 1632")
    h6.phase == 3 and h6.score == 735 and Str.contains(h6.message, "YOU WIN") and
        Str.contains(h6.message, "grade B") and Str.contains(view(h6), "GRADE: B final") and
        Str.contains(view(h6), "DANGER:") and update(h6, 1, "[Example]").ok
}
## Forged ch4 snapshots fail the checksum; genuine ones round-trip.
expect {
    live = update(update(init(0), 1, "challenge"), 1, "answer 918")
    restore("ch4\n6 3 750 6 6 0 3 0 0 0 0 0 0 123\n") == init(0) and
        restore(snapshot(live)) == { ..live, message: status_message(live) } and
        snapshot(restore(snapshot(live))) == snapshot(live)
}
