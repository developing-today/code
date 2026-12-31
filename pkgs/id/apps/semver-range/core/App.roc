import kit.Commands
import kit.Panel
import semver.Semver
import semver.VersionRange
import json.JsonText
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

    stdio_program : { init : U64 -> Model, update : Model, Str -> Model, view : Model -> Str }
    stdio_program = { init, update: |model, line| update(model, 1, line), view: stdio_view }
}

Preset : { name : Str, command : Str }

Model : {
    query : Str,
    expression : Str,
    highest : Str,
    results : List(Str),
    saved : List(Str),
    extra_lines : List(Str),
    message : Str,
    ok : Bool,
    presets : List(Preset),
    pinned : Bool,
    ws_rev : U64,
    ws_history : List(Str),
    seed : U64,
    round : U64,
    variant : U64,
    phase : Str,
    challenge_range : Str,
    candidates : List(Str),
    answer : Str,
    attempts : U64,
    hints_used : U64,
    score : U64,
    debt : U64,
    wins : U64,
    losses : U64,
}

app_id = "semver-range"
title = "SemVer Range Calculator"
help = "Game: play, answer VERSION|none, hint (max 2/round, 30 pts each), give-up, next (after a win), retry (after a loss). Calculator (locked while playing): check RANGE -- VERSION..., sort V1 V2..., explain RANGE, diff V1 V2, intersect R1 -- R2 [-- V...], save [name], load 1|name, presets, unsave name, clear-saved, history, pin, unpin, example, reset (keeps setup/score), help."
example_query = "check ^1.2.3 -- 1.2.3 1.9.0 2.0.0"
maximum_line : U64
maximum_line = 2048

max_presets : U64
max_presets = 16

max_history : U64
max_history = 16

init : U64 -> Model
init = |seed| {
    query: "",
    expression: "",
    highest: "",
    results: [],
    saved: [],
    extra_lines: [],
    message: help,
    ok: Bool.True,
    presets: [],
    pinned: Bool.False,
    ws_rev: 0,
    ws_history: [],
    seed: seed_offset(seed),
    round: 0,
    variant: 0,
    phase: "idle",
    challenge_range: "",
    candidates: [],
    answer: "",
    attempts: 0,
    hints_used: 0,
    score: 0,
    debt: 0,
    wins: 0,
    losses: 0,
}

invalid : Model, Str -> Model
invalid = |model, message| { ..model, message, ok: Bool.False }

has_ws : Model -> Bool
has_ws = |model| !List.is_empty(model.presets) or model.pinned or !List.is_empty(model.extra_lines) or model.ws_rev > 0 or !List.is_empty(model.ws_history)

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

bump_ws_once : Model, Str, Bool -> Model
bump_ws_once = |model, cmd, again| if again {
    bump_ws_once(model, cmd, Bool.False)
} else {
    { ..model, ws_rev: if model.ws_rev < 18446744073709551615 { model.ws_rev + 1 } else { model.ws_rev }, ws_history: push_history(model.ws_history, cmd) }
}

bump_ws : Model, Str -> Model
bump_ws = |model, cmd| bump_ws_once(model, cmd, Bool.False)

is_valid_name : Str -> Bool
is_valid_name = |name| {
    bytes = Str.to_utf8(name)
    len = List.len(bytes)
    len >= 1 and len <= 40 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90) or (b >= 48 and b <= 57) or b == 45 or b == 95 or b == 46)
}

separator : List(Str), U64 -> U64
separator = |words, i| {
    if i >= List.len(words) or Commands.arg(words, i) == "--" { i }
    else { separator(words, i + 1) }
}

## Single compiled call sites for Semver.compare and VersionRange.satisfies.
cmp_ver : Str, Str, Bool -> Try([Older, Same, Newer], [InvalidLeft, InvalidRight])
cmp_ver = |a, b, again| if again { cmp_ver(a, b, Bool.False) } else { Semver.compare(a, b) }

check_branches_loop : List(Str), Str, U64, Bool -> Try(Bool, [InvalidRange, InvalidVersion])
check_branches_loop = |branches, v, idx, matched| match List.get(branches, idx) {
    Err(_) => Ok(matched)
    Ok(b) => match VersionRange.satisfies(b, v) {
        Err(e) => Err(e)
        Ok(hit) => check_branches_loop(branches, v, idx + 1, matched or hit)
    }
}

check_candidates_loop : Str, List(Str), U64, List(Str), Str -> Try({ results : List(Str), highest : Str }, [InvalidRange, InvalidVersion])
check_candidates_loop = |expression, candidates, idx, results, best| match List.get(candidates, idx) {
    Err(_) => Ok({ results, highest: if best == "" { "No match" } else { best } })
    Ok(candidate) => match check_branches_loop([expression], candidate, 0, Bool.False) {
        Err(e) => Err(e)
        Ok(Bool.False) => check_candidates_loop(expression, candidates, idx + 1, List.append(results, "${candidate}: outside range"), best)
        Ok(Bool.True) => {
            next_best = if best == "" or cmp_ver(candidate, best, Bool.False) == Ok(Newer) { candidate } else { best }
            check_candidates_loop(expression, candidates, idx + 1, List.append(results, "${candidate}: match"), next_best)
        }
    }
}

check : Model, List(Str) -> Model
check = |model, words| {
    rest = List.drop_first(words, 1)
    boundary = separator(rest, 0)
    candidates = List.drop_first(rest, boundary + 1)
    if boundary == 0 or boundary >= List.len(rest) or List.is_empty(candidates) or List.len(candidates) > 64 {
        invalid(model, "Use check RANGE -- VERSION with 1 to 64 versions.")
    } else {
        expression = Str.join_with(List.take_first(rest, boundary), " ")
        match check_candidates_loop(expression, candidates, 0, [], "") {
            Err(InvalidRange) => invalid(model, "Enter one exact, caret, tilde, hyphen, or wildcard range.")
            Err(InvalidVersion) => invalid(model, "Each candidate must be a complete SemVer version, for example 1.2.3.")
            Ok(out) => {
                query = Str.join_with(words, " ")
                next = { ..model, expression, highest: out.highest, results: out.results, extra_lines: [], query, message: "Range checked.", ok: Bool.True }
                if has_ws(model) { bump_ws(next, query) } else { next }
            }
        }
    }
}

## ---- Sort, Explain, Diff, Intersect -----------------------------------------

insert_version : List(Str), Str, U64, List(Str) -> List(Str)
insert_version = |sorted, item, idx, acc| match List.get(sorted, idx) {
    Err(_) => List.append(acc, item)
    Ok(cur) => if cmp_ver(item, cur, Bool.False) == Ok(Older) {
        List.concat(List.append(acc, item), List.drop_first(sorted, idx))
    } else {
        insert_version(sorted, item, idx + 1, List.append(acc, cur))
    }
}

sort_loop : List(Str), U64, List(Str) -> Try(List(Str), [BadVer])
sort_loop = |versions, idx, sorted| match List.get(versions, idx) {
    Err(_) => Ok(sorted)
    Ok(v) => match cmp_ver(v, v, Bool.False) {
        Err(_) => Err(BadVer)
        Ok(_) => sort_loop(versions, idx + 1, insert_version(sorted, v, 0, []))
    }
}

numbered_lines : List(Str), Str, Str, U64, List(Str) -> List(Str)
numbered_lines = |items, prefix, sep, i, acc| match List.get(items, i) {
    Err(_) => acc
    Ok(v) => numbered_lines(items, prefix, sep, i + 1, List.append(acc, "${prefix}${(i + 1).to_str()}${sep}${v}"))
}

run_sort : Model, List(Str) -> Model
run_sort = |model, words| {
    versions = List.drop_first(words, 1)
    if List.is_empty(versions) or List.len(versions) > 64 {
        invalid(model, "Use sort V1 [V2 ...] with 1 to 64 SemVer versions.")
    } else {
        match sort_loop(versions, 0, []) {
            Err(_) => invalid(model, "Each version in sort must be a valid SemVer version (MAJOR.MINOR.PATCH).")
            Ok(sorted) => {
                low = List.first(sorted) ?? ""
                high = List.last(sorted) ?? ""
                cmd = Str.join_with(words, " ")
                out = List.concat(
                    ["Sorted (${List.len(sorted).to_str()} versions, lowest ${low}, highest ${high}):"],
                    numbered_lines(sorted, "", ". ", 0, []),
                )
                bump_ws({ ..model, query: cmd, extra_lines: out, message: "Sorted ${List.len(sorted).to_str()} SemVer version(s).", ok: Bool.True }, cmd)
            }
        }
    }
}

explain_branch : Str -> Str
explain_branch = |branch| {
    if Str.starts_with(branch, "^") {
        "Caret ${branch}: compatible with left-most non-zero"
    } else if Str.starts_with(branch, "~") {
        "Tilde ${branch}: patch-level updates"
    } else if Str.starts_with(branch, "<") or Str.starts_with(branch, "=") or Str.starts_with(branch, ">") {
        "Comparator ${branch}: all bounds must hold"
    } else if List.len(Str.split_on(branch, " - ")) > 1 {
        "Hyphen ${branch}: inclusive bounds"
    } else if List.len(Str.split_on(branch, "*")) > 1 or List.len(Str.split_on(branch, "x")) > 1 or List.len(Str.split_on(branch, "X")) > 1 {
        "Wildcard ${branch}: fixed prefix match"
    } else {
        "Exact ${branch}: exact SemVer precedence"
    }
}

filter_range_loop : List(Str), List(Str), U64, List(Str) -> Try(List(Str), [InvalidRange, InvalidVersion])
filter_range_loop = |branches, candidates, idx, acc| match List.get(candidates, idx) {
    Err(_) => Ok(acc)
    Ok(v) => match check_branches_loop(branches, v, 0, Bool.False) {
        Err(e) => Err(e)
        Ok(Bool.True) => filter_range_loop(branches, candidates, idx + 1, List.append(acc, v))
        Ok(Bool.False) => filter_range_loop(branches, candidates, idx + 1, acc)
    }
}

run_explain : Model, List(Str) -> Model
run_explain = |model, words| {
    range = Str.join_with(List.drop_first(words, 1), " ")
    branches = Str.split_on(range, " || ")
    if range == "" {
        invalid(model, "Use explain <range>, e.g. explain ^1.2.3 or explain ~1.2.0 || ^2.0.0.")
    } else if List.len(branches) > 8 {
        invalid(model, "Invalid SemVer range '${range}'.")
    } else {
        match filter_range_loop(branches, ["0.0.0"], 0, []) {
            Err(_) => invalid(model, "Invalid SemVer range '${range}'.")
            Ok(_) => {
                out = List.concat(
                    ["Explain range: ${range}", "Alternatives: ${List.len(branches).to_str()}"],
                    numbered_lines(List.map(branches, explain_branch), "Branch ", ": ", 0, []),
                )
                cmd = "explain ${range}"
                bump_ws({ ..model, query: cmd, extra_lines: out, message: "Explained SemVer range.", ok: Bool.True }, cmd)
            }
        }
    }
}

core_triplet : Str -> { core : Str, major : Str, minor : Str, patch : Str, pre : Str }
core_triplet = |v| {
    no_build = match Str.split_first(v, "+") { Ok(p) => p.before, Err(_) => v }
    (core, pre) = match Str.split_first(no_build, "-") { Ok(p) => (p.before, p.after), Err(_) => (no_build, "") }
    match Str.split_on(core, ".") {
        [maj, min, pat] => { core, major: maj, minor: min, patch: pat, pre }
        _ => { core, major: "", minor: "", patch: "", pre }
    }
}

run_diff : Model, List(Str) -> Model
run_diff = |model, words| {
    if List.len(words) != 3 {
        invalid(model, "Use diff <v1> <v2>, e.g. diff 1.2.3 2.0.0.")
    } else {
        v1 = Commands.arg(words, 1)
        v2 = Commands.arg(words, 2)
        match cmp_ver(v1, v2, Bool.False) {
            Err(InvalidLeft) => invalid(model, "Invalid left SemVer version '${v1}'.")
            Err(InvalidRight) => invalid(model, "Invalid right SemVer version '${v2}'.")
            Ok(prec) => {
                p1 = core_triplet(v1)
                p2 = core_triplet(v2)
                order = match prec {
                    Older => "${v1} < ${v2} (upgrade)"
                    Same => "${v1} == ${v2} (equal precedence)"
                    Newer => "${v1} > ${v2} (downgrade)"
                }
                bump = if p1.major != p2.major {
                    "major"
                } else if p1.minor != p2.minor {
                    "minor"
                } else if p1.patch != p2.patch {
                    "patch"
                } else if p1.pre != p2.pre {
                    "prerelease"
                } else {
                    "none"
                }
                cmd = "diff ${v1} ${v2}"
                out = [
                    "Diff: ${v1} -> ${v2}",
                    "Order: ${order}",
                    "Change class: ${bump}",
                    "Core: ${p1.core} -> ${p2.core}",
                ]
                bump_ws({ ..model, query: cmd, extra_lines: out, message: "Compared ${v1} and ${v2} (${bump}).", ok: Bool.True }, cmd)
            }
        }
    }
}

default_probes : List(Str)
default_probes = Str.split_on("0.0.1 0.1.0 0.2.0 1.0.0 1.1.0 1.2.0 1.2.3 1.2.5 1.3.0 1.5.0 1.9.0 2.0.0 2.1.0 2.5.0 3.0.0", " ")

run_intersect : Model, List(Str) -> Model
run_intersect = |model, words| {
    rest = List.drop_first(words, 1)
    sep1 = separator(rest, 0)
    if sep1 == 0 or sep1 >= List.len(rest) {
        invalid(model, "Use intersect <r1> -- <r2> [-- v1 v2 ...].")
    } else {
        r1 = Str.join_with(List.take_first(rest, sep1), " ")
        after1 = List.drop_first(rest, sep1 + 1)
        sep2 = separator(after1, 0)
        r2 = Str.join_with(List.take_first(after1, sep2), " ")
        custom = if sep2 < List.len(after1) { List.drop_first(after1, sep2 + 1) } else { [] }
        b1 = Str.split_on(r1, " || ")
        b2 = Str.split_on(r2, " || ")
        if r2 == "" or List.len(b1) > 8 or List.len(b2) > 8 {
            invalid(model, "Use intersect <r1> -- <r2> [-- v1 v2 ...].")
        } else if List.len(custom) > 64 {
            invalid(model, "Provide at most 64 candidate versions.")
        } else {
            probes = if List.is_empty(custom) { default_probes } else { custom }
            match filter_range_loop(b1, probes, 0, []) {
                Err(InvalidRange) => invalid(model, "Invalid first SemVer range '${r1}'.")
                Err(InvalidVersion) => invalid(model, "Each candidate version must be valid SemVer.")
                Ok(m1) => match filter_range_loop(b2, m1, 0, []) {
                    Err(InvalidRange) => invalid(model, "Invalid second SemVer range '${r2}'.")
                    Err(InvalidVersion) => invalid(model, "Each candidate version must be valid SemVer.")
                    Ok(both) => {
                        summary = if List.is_empty(both) {
                            "Overlap: disjoint on tested versions"
                        } else {
                            "Overlap (${List.len(both).to_str()}): ${Str.join_with(both, ", ")}"
                        }
                        cmd = Str.join_with(words, " ")
                        out = ["Range A: ${r1}", "Range B: ${r2}", summary]
                        bump_ws({ ..model, query: cmd, extra_lines: out, message: if List.is_empty(both) { "No overlapping versions found in probe set." } else { "Found ${List.len(both).to_str()} overlapping version(s)." }, ok: Bool.True }, cmd)
                    }
                }
            }
        }
    }
}

## ---- Legacy & Named Presets / Workspace -------------------------------------

load_index : Str -> U64
load_index = |text| match text {
    "1" => 0
    "2" => 1
    "3" => 2
    "4" => 3
    "5" => 4
    _ => 5
}

bad_ctrl_at : List(U8), U64, Bool -> Bool
bad_ctrl_at = |bs, i, prev_c2| match List.get(bs, i) {
    Err(_) => Bool.False
    Ok(b) => {
        c0_or_del = (b < 32 and b != 9 and b != 10 and b != 13) or b == 127
        c1 = prev_c2 and b >= 128 and b <= 159
        if c0_or_del or c1 { Bool.True } else { bad_ctrl_at(bs, i + 1, b == 194) }
    }
}

has_disallowed_control : Str -> Bool
has_disallowed_control = |text| bad_ctrl_at(Str.to_utf8(text), 0, Bool.False)

has_preset : List(Preset), Str, U64 -> Bool
has_preset = |ps, name, i| match List.get(ps, i) {
    Err(_) => Bool.False
    Ok(p) => if p.name == name { Bool.True } else { has_preset(ps, name, i + 1) }
}

save_cmd : Model, List(Str) -> Model
save_cmd = |model, words| {
    count = List.len(words)
    if count == 1 {
        if model.query == "" {
            invalid(model, "Check a range before saving it.")
        } else if List.any(model.saved, |query| query == model.query) {
            { ..model, message: "That query is already saved.", ok: Bool.True }
        } else if List.len(model.saved) >= 5 {
            invalid(model, "Five queries are saved. Use clear-saved to make room.")
        } else {
            { ..model, saved: List.append(model.saved, model.query), message: "Query saved.", ok: Bool.True }
        }
    } else if count == 2 {
        pname = Commands.arg(words, 1)
        exists = has_preset(model.presets, pname, 0)
        if !is_valid_name(pname) {
            invalid(model, "Use save <name> with 1 to 40 letters, digits, -, _ or ..")
        } else if model.query == "" {
            invalid(model, "Run a check, sort, explain, diff or intersect command before saving a preset.")
        } else if !exists and List.len(model.presets) >= max_presets {
            invalid(model, "At most 16 named presets can be saved. Use unsave <name> first.")
        } else {
            presets = if exists {
                List.map(model.presets, |p| if p.name == pname { { name: pname, command: model.query } } else { p })
            } else {
                List.append(model.presets, { name: pname, command: model.query })
            }
            bump_ws({ ..model, presets, message: "Saved preset '${pname}'.", ok: Bool.True }, "save ${pname}")
        }
    } else {
        invalid(model, "ERROR: use save or save <name>, with no extra words.")
    }
}

load_cmd : Model, List(Str), U64 -> Model
load_cmd = |model, words, depth| {
    if List.len(words) != 2 {
        invalid(model, "ERROR: use load 1|name, with no extra words.")
    } else if depth > 0 {
        invalid(model, "Nested load is not allowed.")
    } else {
        target = Commands.arg(words, 1)
        idx = load_index(target)
        resolved = if idx < 5 {
            query = List.get(model.saved, idx) ?? ""
            if query == "" { Err("No saved query at that number.") } else { Ok({ cmd: query, prefix: "" }) }
        } else {
            match List.find_first(model.presets, |p| p.name == target) {
                Err(_) => Err("No saved query at that number or preset named '${target}'.")
                Ok(found) => Ok({ cmd: found.command, prefix: "Loaded preset '${target}': " })
            }
        }
        match resolved {
            Err(msg) => invalid(model, msg)
            Ok(item) => {
                replayed = run_raw(model, item.cmd, depth + 1)
                if replayed.ok and item.prefix != "" { { ..replayed, message: "${item.prefix}${replayed.message}" } } else { replayed }
            }
        }
    }
}

## ---- Arcade Challenge -------------------------------------------------------
## Pick the highest candidate matching the range (or `answer none`).
## The calculator is an oracle, so it is locked while a round is playing.

challenge_table : List({ range : Str, cands : Str })
challenge_table = [
    { range: "^1.4.0", cands: "1.3.9 1.4.0 1.9.9 2.0.0" },
    { range: "~1.2.3", cands: "1.2.2 1.2.8 1.3.0 1.2.9" },
    { range: "^0.2.3", cands: "0.2.3 0.2.9 0.3.0 1.0.0" },
    { range: "^0.0.3", cands: "0.0.3 0.0.4 0.1.0 1.0.0" },
    { range: "1.2.x", cands: "1.2.0 1.2.9 1.3.0 2.2.0" },
    { range: "~5.2.0", cands: "5.1.9 5.3.0 6.2.0 4.2.0" },
    { range: "1.0 - 2.3", cands: "0.9.9 1.0.0 2.3.9 2.4.0" },
    { range: "*", cands: "1.0.0 2.0.0-beta 1.9.0 0.5.0" },
    { range: "~0.4", cands: "0.4.0 0.4.9 0.5.0 1.4.0" },
    { range: "2.x", cands: "1.9.9 2.0.0 2.7.1 3.0.0" },
    { range: "^0.9.0", cands: "0.9.0 0.9.8 0.10.0 1.0.0" },
    { range: "1.5.0", cands: "1.4.9 1.5.0 1.5.1 2.5.0" },
]

mod12 : U64 -> U64
mod12 = |n| if n >= 12 { mod12(n - 12) } else { n }

seed_offset_loop : List(U8), U64, U64 -> U64
seed_offset_loop = |bs, i, acc| match List.get(bs, i) {
    Err(_) => acc
    Ok(b) => seed_offset_loop(bs, i + 1, mod12(acc * 10 + (b - 48).to_u64()))
}

seed_offset : U64 -> U64
seed_offset = |seed| seed_offset_loop(Str.to_utf8(seed.to_str()), 0, 0)

attempts_for : U64 -> U64
attempts_for = |round| if round <= 3 { 3 } else { 2 }

reward_for : U64 -> U64
reward_for = |round| {
    raw = 100 + 25 * (if round > 0 { round - 1 } else { 0 })
    if raw > 250 { 250 } else { raw }
}

charge : Model, U64 -> Model
charge = |model, amount| if model.score >= amount {
    { ..model, score: model.score - amount }
} else {
    { ..model, score: 0, debt: model.debt + (amount - model.score) }
}

award : Model, U64 -> Model
award = |model, amount| if amount >= model.debt {
    { ..model, debt: 0, score: model.score + (amount - model.debt) }
} else {
    { ..model, debt: model.debt - amount }
}

start_round : Model, U64, U64 -> Model
start_round = |model, round, variant| {
    idx = mod12(seed_offset(model.seed) + (round - 1) + variant * 5)
    entry = List.get(challenge_table, idx) ?? { range: "^1.4.0", cands: "1.3.9 1.4.0 1.9.9 2.0.0" }
    candidates = Str.split_on(entry.cands, " ")
    answer = match check_candidates_loop(entry.range, candidates, 0, [], "") {
        Ok(out) => out.highest
        Err(_) => "No match"
    }
    {
        ..model,
        round,
        variant,
        phase: "playing",
        challenge_range: entry.range,
        candidates,
        answer,
        attempts: attempts_for(round),
        hints_used: 0,
        query: "",
        expression: "",
        highest: "",
        results: [],
        extra_lines: [],
        message: "Round ${round.to_str()}: answer the highest version matching ${entry.range}, or answer none. Reward ${reward_for(round).to_str()} pts.",
        ok: Bool.True,
    }
}

play_cmd : Model, List(Str) -> Model
play_cmd = |model, words| {
    if List.len(words) != 1 {
        invalid(model, "ERROR: play takes no extra words.")
    } else if model.phase == "playing" {
        invalid(model, "ERROR: a round is already playing; answer, hint or give-up.")
    } else if model.phase == "won" {
        invalid(model, "ERROR: round won; use next to escalate.")
    } else if model.phase == "lost" {
        invalid(model, "ERROR: round lost; use retry for a fresh challenge.")
    } else {
        start_round(model, 1, 0)
    }
}

next_cmd : Model, List(Str) -> Model
next_cmd = |model, words| {
    if List.len(words) != 1 {
        invalid(model, "ERROR: next takes no extra words.")
    } else if model.phase != "won" {
        invalid(model, "ERROR: next is only available after a win.")
    } else {
        start_round(model, model.round + 1, 0)
    }
}

retry_cmd : Model, List(Str) -> Model
retry_cmd = |model, words| {
    if List.len(words) != 1 {
        invalid(model, "ERROR: retry takes no extra words.")
    } else if model.phase != "lost" {
        invalid(model, "ERROR: retry is only available after a loss.")
    } else {
        start_round(model, model.round, model.variant + 1)
    }
}

give_up_cmd : Model, List(Str) -> Model
give_up_cmd = |model, words| {
    if List.len(words) != 1 {
        invalid(model, "ERROR: give-up takes no extra words.")
    } else if model.phase != "playing" {
        invalid(model, "ERROR: no round is playing.")
    } else {
        { ..model, phase: "lost", attempts: 0, losses: model.losses + 1, message: "Gave up. The highest match was ${model.answer}. Use retry.", ok: Bool.True }
    }
}

first_non_answer : List(Str), Str, U64 -> Str
first_non_answer = |cands, answer, i| match List.get(cands, i) {
    Err(_) => ""
    Ok(c) => if c != answer { c } else { first_non_answer(cands, answer, i + 1) }
}

hint_cmd : Model, List(Str) -> Model
hint_cmd = |model, words| {
    if List.len(words) != 1 {
        invalid(model, "ERROR: hint takes no extra words.")
    } else if model.phase != "playing" {
        invalid(model, "ERROR: hints are only available while a round is playing.")
    } else if model.hints_used >= 2 {
        invalid(model, "NOTICE: hint cap reached (2 per round); nothing charged.")
    } else {
        charged = charge(model, 30)
        text = if model.hints_used == 0 {
            count = match filter_range_loop([model.challenge_range], model.candidates, 0, []) {
                Ok(matched) => List.len(matched)
                Err(_) => 0
            }
            "Hint: ${count.to_str()} of ${List.len(model.candidates).to_str()} candidates match the range. (-30 pts)"
        } else {
            "Hint: ${first_non_answer(model.candidates, model.answer, 0)} is not the answer. (-30 pts)"
        }
        { ..charged, hints_used: model.hints_used + 1, message: text, ok: Bool.True }
    }
}

lower_str : Str -> Str
lower_str = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

answer_cmd : Model, List(Str) -> Model
answer_cmd = |model, words| {
    if List.len(words) != 2 {
        invalid(model, "ERROR: use answer VERSION or answer none, with no extra words.")
    } else if model.phase != "playing" {
        invalid(model, "ERROR: no round is playing; use play, next or retry.")
    } else {
        guess = Commands.arg(words, 1)
        is_none = lower_str(guess) == "none"
        if !is_none and !List.contains(model.candidates, guess) {
            invalid(model, "NOTICE: '${guess}' is not one of the candidates; no attempt consumed.")
        } else if (is_none and model.answer == "No match") or guess == model.answer {
            paid = award(model, reward_for(model.round))
            { ..paid, phase: "won", wins: model.wins + 1, message: "Correct: ${model.answer} is the highest match. +${reward_for(model.round).to_str()} pts. Use next.", ok: Bool.True }
        } else {
            charged = charge(model, 25)
            left = if model.attempts > 0 { model.attempts - 1 } else { 0 }
            if left == 0 {
                { ..charged, phase: "lost", attempts: 0, losses: model.losses + 1, message: "Wrong, and no attempts left. The highest match was ${model.answer}. -25 pts. Use retry.", ok: Bool.True }
            } else {
                { ..charged, attempts: left, message: "Wrong. ${left.to_str()} attempt(s) left. -25 pts.", ok: Bool.True }
            }
        }
    }
}

grade : Model -> Str
grade = |model| {
    done = model.wins + model.losses
    if done == 0 {
        "ungraded"
    } else if model.wins * 10 >= done * 9 and model.debt == 0 {
        "S"
    } else if model.wins * 4 >= done * 3 {
        "A"
    } else if model.wins * 5 >= done * 3 {
        "B"
    } else if model.wins * 5 >= done * 2 {
        "C"
    } else if model.wins * 4 >= done {
        "D"
    } else {
        "F"
    }
}

status_line : Model -> Str
status_line = |model| "Score: ${model.score.to_str()}  Debt: ${model.debt.to_str()}  Round: ${model.round.to_str()}  Wins: ${model.wins.to_str()}  Losses: ${model.losses.to_str()}  Grade: ${grade(model)}"

game_lines : Model -> List(Str)
game_lines = |model| {
    if model.phase == "idle" {
        []
    } else {
        head = [
            "Challenge round ${model.round.to_str()} — Range: ${model.challenge_range}",
            "Candidates: ${Str.join_with(model.candidates, " ")}",
            "Attempts left: ${model.attempts.to_str()}  Hints used: ${model.hints_used.to_str()}/2  Reward: ${reward_for(model.round).to_str()} pts",
            status_line(model),
        ]
        tail = if model.phase == "won" {
            ["Result: won — highest match was ${model.answer}."]
        } else if model.phase == "lost" {
            ["Result: lost — highest match was ${model.answer}."]
        } else {
            ["Answer the highest matching candidate, or answer none."]
        }
        List.concat(head, tail)
    }
}

action_tokens : Model -> List(Str)
action_tokens = |model| if model.phase == "playing" {
        answers = List.map(model.candidates, |c| "answer ${c}")
        with_none = List.append(answers, "answer none")
        with_hint = if model.hints_used < 2 { List.append(with_none, "hint") } else { with_none }
        List.append(with_hint, "give-up")
    } else if model.phase == "won" {
        ["next", "example"]
    } else if model.phase == "lost" {
        ["retry", "example"]
    } else {
        base = ["play", "example"]
        with_save = if model.query != "" { List.append(base, "save") } else { base }
        with_load = if !List.is_empty(model.saved) { List.append(with_save, "load 1") } else { with_save }
        if !List.is_empty(model.presets) { List.append(with_load, "presets") } else { with_load }
    }

buttons_line : Model -> Str
buttons_line = |m| "Buttons: ${Str.join_with(action_tokens(m), " | ")}"

goal_line : Str
goal_line = "GOAL: play, then answer the highest candidate matching the range (or answer none) before attempts run out; next escalates after a win."

danger_line : Str
danger_line = "DANGER: a wrong answer burns an attempt and 25 pts; hints cost 30 pts each (max 2/round, debt if broke, never refunded by reset/retry); the calculator oracle is locked while playing."

reset_model : Model -> Model
reset_model = |model| {
    base = init(model.seed)
    {
    ..base,
    saved: model.saved,
    presets: model.presets,
    pinned: model.pinned,
    ws_rev: model.ws_rev,
    ws_history: model.ws_history,
    round: model.round,
    variant: model.variant,
    phase: model.phase,
    challenge_range: model.challenge_range,
    candidates: model.candidates,
    answer: model.answer,
    attempts: model.attempts,
    hints_used: model.hints_used,
    score: model.score,
    debt: model.debt,
    wins: model.wins,
    losses: model.losses,
    message: "Reset: current result cleared; saved queries, presets, seed, round and score kept.",
    ok: Bool.True,
    }
}

canonical_verb : Str -> Str
canonical_verb = |raw| match lower_str(raw) {
    "start" => "play"
    "guess" => "answer"
    "forfeit" => "give-up"
    other => other
}

apply_cmd : Model, List(Str), U64 -> Model
apply_cmd = |model, words, depth| {
    verb = canonical_verb(Commands.arg(words, 0))
    canon = List.concat([verb], List.drop_first(words, 1))
    oracle = List.contains(["check", "sort", "explain", "diff", "intersect", "example", "load", "presets", "history", "save"], verb)
    if model.phase == "playing" and oracle {
        invalid(model, "ERROR: calculator oracle is locked while a round is playing; answer, hint, give-up, reset or help. Nothing consumed.")
    } else {
        apply_canonical(model, canon, depth)
    }
}

apply_canonical : Model, List(Str), U64 -> Model
apply_canonical = |model, words, depth| match Commands.arg(words, 0) {
    "play" => play_cmd(model, words)
    "answer" => answer_cmd(model, words)
    "hint" => hint_cmd(model, words)
    "next" => next_cmd(model, words)
    "retry" => retry_cmd(model, words)
    "give-up" => give_up_cmd(model, words)
    "example" => if List.len(words) == 1 { check(model, ["check", "^1.2.3", "--", "1.2.3", "1.9.0", "2.0.0"]) } else { invalid(model, "ERROR: example takes no extra words.") }
    "reset" => if List.len(words) == 1 { reset_model(model) } else { invalid(model, "ERROR: reset takes no extra words.") }
    "help" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: help } } else { invalid(model, "ERROR: help takes no extra words.") }
    "check" => check(model, words)
    "sort" => run_sort(model, words)
    "explain" => run_explain(model, words)
    "diff" => run_diff(model, words)
    "intersect" => run_intersect(model, words)
    "save" => save_cmd(model, words)
    "load" => load_cmd(model, words, depth)
    "presets" if List.len(words) == 1 => {
        if List.is_empty(model.presets) {
            { ..model, extra_lines: ["No named presets."], message: "No named presets yet. Use save <name>.", ok: Bool.True }
        } else {
            out = List.map(model.presets, |p| "${p.name}: ${p.command}")
            { ..model, extra_lines: out, message: "Listing ${List.len(model.presets).to_str()} named preset(s).", ok: Bool.True }
        }
    }
    "unsave" if List.len(words) == 2 => {
        pname = Commands.arg(words, 1)
        if !has_preset(model.presets, pname, 0) {
            invalid(model, "No saved preset named '${pname}'.")
        } else {
            bump_ws({ ..model, presets: List.keep_if(model.presets, |p| p.name != pname), message: "Removed preset '${pname}'.", ok: Bool.True }, "unsave ${pname}")
        }
    }
    "history" if List.len(words) == 1 => {
        hist = effective_history(model)
        if List.is_empty(hist) {
            { ..model, extra_lines: ["No command history yet."], message: "No commands recorded yet.", ok: Bool.True }
        } else {
            { ..model, extra_lines: numbered_lines(hist, "", ". ", 0, []), message: "Showing ${List.len(hist).to_str()} history entries.", ok: Bool.True }
        }
    }
    "pin" if List.len(words) == 1 => bump_ws({ ..model, pinned: Bool.True, message: "Workspace pinned for permanent backup.", ok: Bool.True }, "pin")
    "unpin" if List.len(words) == 1 => bump_ws({ ..model, pinned: Bool.False, message: "Workspace unpinned (auto_saved).", ok: Bool.True }, "unpin")
    "clear-saved" if List.len(words) == 1 => { ..model, saved: [], message: "Saved queries cleared; current result kept.", ok: Bool.True }
    other => invalid(model, "ERROR: unknown command or wrong number of words: '${other}'. ${help}")
}

run_raw : Model, Str, U64 -> Model
run_raw = |model, raw, depth| if has_disallowed_control(raw) {
    invalid(model, "Remove invisible control characters and retry.")
} else {
    parsed = match Commands.read(raw, maximum_line) {
        TooLong => Err(invalid(model, "Use at most 2048 UTF-8 bytes in one command."))
        Multiline => Err(invalid(model, Commands.multiline_message))
        Help => Err({ ..model, ok: Bool.True, message: help })
        Reset => Err(reset_model(model))
        Example => if model.phase == "playing" { Err(invalid(model, "ERROR: calculator oracle is locked while a round is playing; answer, hint, give-up, reset or help. Nothing consumed.")) } else { Ok(["check", "^1.2.3", "--", "1.2.3", "1.9.0", "2.0.0"]) }
        Submit(words) => Ok(words)
    }
    match parsed {
        Err(m) => m
        Ok(words) => apply_cmd(model, words, depth)
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| run_raw(model, raw, 0)

lines : Model -> List(Str)
lines = |model| {
    current = if !List.is_empty(model.extra_lines) {
        model.extra_lines
    } else if model.query == "" {
        []
    } else {
        List.concat(["Range: ${model.expression}", "Highest: ${model.highest}"], model.results)
    }
    history = numbered_lines(model.saved, "", ": ", 0, [])
    List.concat(game_lines(model), List.concat(current, List.concat(["Saved queries:"], if List.is_empty(history) { ["None"] } else { history })))
}

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| {
    data = panel(m)
    shown = Panel.with_lines(data, List.concat(data.lines, [goal_line, danger_line, status_line(m)]))
    actions = List.map_with_index(action_tokens(m), |command, index| {
        { id: "command-${index.to_str()}", action: command, label: command }
    })
    Panel.render(shown, actions)
}

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${goal_line}\n${danger_line}\n${status_line(model)}\n${buttons_line(model)}"

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

## ---- Lean JSON Helpers ------------------------------------------------------

json_bool_str : Bool -> Str
json_bool_str = |b| if b { "true" } else { "false" }

json_str_list : List(Str) -> Str
json_str_list = |items| "[${Str.join_with(List.map(items, Line.json_quote), ",")}]"

json_presets : List(Preset) -> Str
json_presets = |presets| "[${Str.join_with(List.map(presets, |p| "{\"name\":${Line.json_quote(p.name)},\"command\":${Line.json_quote(p.command)}}"), ",")}]"

effective_rev : Model -> U64
effective_rev = |model| if model.ws_rev > 0 { model.ws_rev } else if model.query != "" or !List.is_empty(model.saved) { 1 + List.len(model.saved) } else { 0 }

effective_history : Model -> List(Str)
effective_history = |model| {
    if !List.is_empty(model.ws_history) {
        model.ws_history
    } else if model.query != "" {
        [model.query]
    } else {
        []
    }
}

persistence_hint : Model -> Str
persistence_hint = |model| {
    if model.pinned {
        "pinned_permanent"
    } else if model.query == "" and List.is_empty(model.saved) and List.is_empty(model.presets) and List.is_empty(model.ws_history) {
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
    "{\"app_id\":${Line.json_quote(app_id)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"lines\":${json_str_list(lines(model))},\"workspace_schema\":\"id.workspace/v1\",\"persistence_hint\":${Line.json_quote(persistence_hint(model))},\"workspace_export\":${workspace_export_str(model)},\"graph_proposal\":${Line.json_quote(graph_proposal_str(model))}}"
}

## ---- Dual-Mode Snapshot / Restore -------------------------------------------

has_game : Model -> Bool
has_game = |model| model.round > 0 or model.score > 0 or model.debt > 0 or model.wins > 0 or model.losses > 0 or model.phase != "idle"

snapshot : Model -> Str
snapshot = |model| {
    if !has_ws(model) and !has_game(model) and !(model.query == "" and !List.is_empty(model.saved)) {
        if model.query == "" { "" } else { Str.join_with(List.concat([model.query], model.saved), "\n") }
    } else {
        "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":${Line.json_quote(app_id)},\"query\":${Line.json_quote(model.query)},\"expression\":${Line.json_quote(model.expression)},\"highest\":${Line.json_quote(model.highest)},\"results\":${json_str_list(model.results)},\"extra_lines\":${json_str_list(model.extra_lines)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"saved\":${json_str_list(model.saved)},\"pinned\":${json_bool_str(model.pinned)},\"ws_rev\":${model.ws_rev.to_str()},\"presets\":${json_presets(model.presets)},\"history\":${json_str_list(model.ws_history)},\"seed\":${model.seed.to_str()},\"round\":${model.round.to_str()},\"variant\":${model.variant.to_str()},\"phase\":${Line.json_quote(model.phase)},\"challenge_range\":${Line.json_quote(model.challenge_range)},\"candidates\":${json_str_list(model.candidates)},\"attempts\":${model.attempts.to_str()},\"hints_used\":${model.hints_used.to_str()},\"score\":${model.score.to_str()},\"debt\":${model.debt.to_str()},\"wins\":${model.wins.to_str()},\"losses\":${model.losses.to_str()}}"
    }
}

value_at : List({ key : Str, value : Str }), Str, U64 -> Str
value_at = |ms, key, i| match List.get(ms, i) {
    Err(_) => ""
    Ok(m) => if m.key == key { m.value } else { value_at(ms, key, i + 1) }
}

value_of : List({ key : Str, value : Str }), Str -> Str
value_of = |ms, key| value_at(ms, key, 0)

split_json_arr : Str -> List(Str)
split_json_arr = |raw| {
    bs = Str.to_utf8(raw)
    len = List.len(bs)
    if len < 2 or (List.get(bs, 0) ?? 0) != 91 or (List.get(bs, len - 1) ?? 0) != 93 {
        []
    } else {
        arr_walk(bs, 1, len - 1, 1, 0, Bool.False, Bool.False, [])
    }
}

arr_walk : List(U8), U64, U64, U64, U64, Bool, Bool, List(Str) -> List(Str)
arr_walk = |bs, i, stop, start, depth, in_str, esc, acc| {
    if i >= stop {
        tail = Str.trim(Str.from_utf8_lossy(List.sublist(bs, { start, len: stop - start })))
        if tail == "" { acc } else { List.append(acc, tail) }
    } else {
        c = List.get(bs, i) ?? 0
        if in_str {
            if esc {
                arr_walk(bs, i + 1, stop, start, depth, Bool.True, Bool.False, acc)
            } else if c == 92 {
                arr_walk(bs, i + 1, stop, start, depth, Bool.True, Bool.True, acc)
            } else if c == 34 {
                arr_walk(bs, i + 1, stop, start, depth, Bool.False, Bool.False, acc)
            } else {
                arr_walk(bs, i + 1, stop, start, depth, Bool.True, Bool.False, acc)
            }
        } else if c == 34 {
            arr_walk(bs, i + 1, stop, start, depth, Bool.True, Bool.False, acc)
        } else if c == 123 or c == 91 {
            arr_walk(bs, i + 1, stop, start, depth + 1, Bool.False, Bool.False, acc)
        } else if (c == 125 or c == 93) and depth > 0 {
            arr_walk(bs, i + 1, stop, start, depth - 1, Bool.False, Bool.False, acc)
        } else if c == 44 and depth == 0 {
            elem = Str.trim(Str.from_utf8_lossy(List.sublist(bs, { start, len: i - start })))
            next_acc = if elem == "" { acc } else { List.append(acc, elem) }
            arr_walk(bs, i + 1, stop, i + 1, 0, Bool.False, Bool.False, next_acc)
        } else {
            arr_walk(bs, i + 1, stop, start, depth, Bool.False, Bool.False, acc)
        }
    }
}

json_plain_once : Str, Bool -> Str
json_plain_once = |raw, again| if again { json_plain_once(raw, Bool.False) } else { JsonText.plain(raw) }

field_plain : List({ key : Str, value : Str }), Str -> Str
field_plain = |ms, key| json_plain_once(value_of(ms, key), Bool.False)

field_items : List({ key : Str, value : Str }), Str, U64 -> List(Str)
field_items = |ms, key, cap| plain_items_loop(split_json_arr(value_of(ms, key)), 0, cap, [])

plain_items_loop : List(Str), U64, U64, List(Str) -> List(Str)
plain_items_loop = |items, idx, cap, acc| {
    if idx >= cap {
        acc
    } else {
        match List.get(items, idx) {
            Err(_) => acc
            Ok(item) => {
                s = json_plain_once(item, Bool.False)
                next = if Str.count_utf8_bytes(s) <= maximum_line { List.append(acc, s) } else { acc }
                plain_items_loop(items, idx + 1, cap, next)
            }
        }
    }
}

plain_presets_loop : List(Str), U64, List(Preset) -> List(Preset)
plain_presets_loop = |items, idx, acc| {
    if idx >= max_presets {
        acc
    } else {
        match List.get(items, idx) {
            Err(_) => acc
            Ok(raw_p) => {
                pm = JsonText.members(raw_p)
                pname = field_plain(pm, "name")
                pcmd = field_plain(pm, "command")
                next = if is_valid_name(pname) and pcmd != "" and Str.count_utf8_bytes(pcmd) <= maximum_line and !has_preset(acc, pname, 0) {
                    List.append(acc, { name: pname, command: pcmd })
                } else {
                    acc
                }
                plain_presets_loop(items, idx + 1, next)
            }
        }
    }
}

parse_u64_18 : List(U8), U64, U64 -> Try(U64, [Bad])
parse_u64_18 = |bs, idx, acc| {
    len = List.len(bs)
    if len == 0 or len > 18 {
        Err(Bad)
    } else if idx >= len {
        Ok(acc)
    } else {
        b = List.get(bs, idx) ?? 0
        if b >= 48 and b <= 57 {
            parse_u64_18(bs, idx + 1, acc * 10 + (b - 48).to_u64())
        } else {
            Err(Bad)
        }
    }
}

field_u64 : List({ key : Str, value : Str }), Str, U64 -> U64
field_u64 = |ms, key, cap| match parse_u64_18(Str.to_utf8(value_of(ms, key)), 0, 0) {
    Ok(n) => if n > cap { cap } else { n }
    Err(_) => 0
}

restore_json : Str -> Model
restore_json = |text| {
    ms = JsonText.members(text)
    if has_disallowed_control(text) or List.is_empty(ms) or field_plain(ms, "schema") != "id.workspace/v1" or field_plain(ms, "app_id") != app_id {
        init(0)
    } else {
        query = field_plain(ms, "query")
        expression = field_plain(ms, "expression")
        highest = field_plain(ms, "highest")
        results = field_items(ms, "results", 64)
        extra_lines = field_items(ms, "extra_lines", 80)
        msg = field_plain(ms, "message")
        if Str.count_utf8_bytes(query) > maximum_line or Str.count_utf8_bytes(expression) > maximum_line or Str.count_utf8_bytes(highest) > maximum_line or Str.count_utf8_bytes(msg) > maximum_line {
            init(0)
        } else {
            ok_val = value_of(ms, "ok") != "false"
            pinned = value_of(ms, "pinned") == "true"
            ws_rev = match parse_u64_18(Str.to_utf8(value_of(ms, "ws_rev")), 0, 0) {
                Ok(n) if n <= 999999999999999999 => n
                _ => 0
            }
            saved = field_items(ms, "saved", 5)
            presets = plain_presets_loop(split_json_arr(value_of(ms, "presets")), 0, [])
            ws_history = field_items(ms, "history", max_history)
            round = field_u64(ms, "round", 1000)
            wins_raw = field_u64(ms, "wins", 1000)
            wins = if wins_raw > round { round } else { wins_raw }
            losses = field_u64(ms, "losses", 10000)
            score_raw = field_u64(ms, "score", 250000)
            score = if score_raw > wins * 250 { wins * 250 } else { score_raw }
            debt = field_u64(ms, "debt", 100000)
            raw_phase = field_plain(ms, "phase")
            raw_range = field_plain(ms, "challenge_range")
            raw_candidates = field_items(ms, "candidates", 8)
            checked = check_candidates_loop(raw_range, raw_candidates, 0, [], "")
            game_ok = (raw_phase == "playing" or raw_phase == "won" or raw_phase == "lost") and round >= 1 and List.len(raw_candidates) >= 2 and List.len(raw_candidates) <= 8 and Str.count_utf8_bytes(raw_range) <= 64
            phase = if game_ok {
                match checked {
                    Ok(_) => raw_phase
                    Err(_) => "idle"
                }
            } else {
                "idle"
            }
            answer = if phase == "idle" {
                ""
            } else {
                match checked {
                    Ok(out) => out.highest
                    Err(_) => ""
                }
            }
            attempts_raw = field_u64(ms, "attempts", 3)
            attempts = if phase == "playing" and attempts_raw == 0 { 1 } else if phase == "idle" { 0 } else { attempts_raw }
            {
                query,
                expression,
                highest,
                results,
                saved,
                extra_lines,
                message: if msg == "" { help } else { msg },
                ok: ok_val,
                presets,
                pinned,
                ws_rev,
                ws_history,
                seed: seed_offset(field_u64(ms, "seed", 1000000)),
                round: if phase == "idle" and round == 0 { 0 } else { round },
                variant: field_u64(ms, "variant", 1000),
                phase,
                challenge_range: if phase == "idle" { "" } else { raw_range },
                candidates: if phase == "idle" { [] } else { raw_candidates },
                answer,
                attempts,
                hints_used: if phase == "idle" { 0 } else { field_u64(ms, "hints_used", 2) },
                score,
                debt,
                wins,
                losses,
            }
        }
    }
}

restore_legacy_rows : List(Str), U64, Model -> Model
restore_legacy_rows = |rows, idx, acc| match List.get(rows, idx) {
    Err(_) => acc
    Ok(row) => {
        checked = if Str.starts_with(Str.trim(row), "check ") {
            run_raw(init(0), row, 1)
        } else {
            invalid(init(0), help)
        }
        if idx == 0 {
            if !checked.ok { init(0) } else { restore_legacy_rows(rows, 1, checked) }
        } else if idx > 5 {
            acc
        } else if checked.ok and !List.any(acc.saved, |q| q == checked.query) {
            restore_legacy_rows(rows, idx + 1, { ..acc, saved: List.append(acc.saved, checked.query) })
        } else {
            restore_legacy_rows(rows, idx + 1, acc)
        }
    }
}

restore : Str -> Model
restore = |text| {
    if text == "" or Str.count_utf8_bytes(text) > 65536 {
        init(0)
    } else if Str.starts_with(text, "{") {
        restore_json(text)
    } else if Str.count_utf8_bytes(text) > 12300 {
        init(0)
    } else {
        restore_legacy_rows(Str.split_on(text, "\n"), 0, init(0))
    }
}

## ---- Existing Oracles (All Preserved 100%) ----------------------------------


semantic_document_ok : Model -> Bool
semantic_document_ok = |m| {
    rendered = view(m)
    match RocJson.decode(rendered) {
        Ok(doc) => RocJson.get_string_or(doc, "kind", "") == "semantic" and Str.contains(rendered, "GOAL:") and !Str.contains(rendered, "Buttons:")
        Err(_) => Bool.False
    }
}

expect semantic_document_ok(init(0))
expect semantic_document_ok(update(init(0), 1, example_query))
expect semantic_document_ok(update(init(0), 1, "play"))

expect {
    model = update(init(0), 1, "example")
    model.highest == "1.9.0" and model.results == ["1.2.3: match", "1.9.0: match", "2.0.0: outside range"]
}

expect update(init(0), 1, "check ~1.2.3 -- 1.2.2 1.2.8 1.3.0").highest == "1.2.8"
expect update(init(0), 1, "check 1.0 - 2.3 -- 1.0.0 2.3.9 2.4.0").highest == "2.3.9"
expect update(init(0), 1, "check * -- 2.0.0-beta").highest == "No match"
expect update(init(0), 1, "check ^0.0.3 -- 0.0.3 0.0.4").highest == "0.0.3"

expect {
    valid = update(init(0), 1, "example")
    invalid_candidate = update(valid, 1, "check ^1.2.3 -- 1.9")
    unsupported = update(valid, 1, "check >=1 -- 1.2.3")
    !invalid_candidate.ok and !unsupported.ok and snapshot(valid) == snapshot(invalid_candidate) and lines(valid) == lines(unsupported)
}

expect {
    original = update(update(init(0), 1, "example"), 1, "save")
    changed = update(original, 1, "check ~1.2 -- 1.2.7 1.3.0")
    restored = restore(snapshot(changed))
    loaded = update(restored, 1, "load 1")
    reset = update(loaded, 1, "reset")
    restored == changed and view(restored) == view(changed) and loaded.highest == "1.9.0"
        and reset.query == "" and reset.saved == loaded.saved and restore(snapshot(reset)).saved == loaded.saved
        and List.is_empty(update(loaded, 1, "clear-saved").saved)
}

expect {
    original = update(init(0), 1, "example")
    original == restore(snapshot(original)) and Str.contains(records(original), app_id)
        and Str.contains(stdio_view(original), "Highest: 1.9.0") and wants(original) == "{}"
}

expect {
    valid = update(init(0), 1, "example")
    contaminated = Str.concat("check 1.x -- 1.2.", Str.concat(Str.from_utf8_lossy([0]), "3"))
    rejected = update(valid, 1, contaminated)
    !rejected.ok and snapshot(rejected) == snapshot(valid)
        and rejected.message == "Remove invisible control characters and retry."
}

expect {
    valid = update(init(0), 1, "example")
    c1 = Str.from_utf8_lossy([194, 133])
    contaminated = Str.concat("check 1.x -- 1.2.", Str.concat(c1, "3"))
    rejected = update(valid, 1, contaminated)
    !rejected.ok and snapshot(rejected) == snapshot(valid)
        and rejected.message == "Remove invisible control characters and retry."
}

## ---- Hardened M4 Oracles ----------------------------------------------------

expect {
    s = update(init(0), 1, "sort 2.0.0 1.0.0-alpha 1.0.0 1.2.3")
    s.ok and List.contains(lines(s), "1. 1.0.0-alpha") and List.contains(lines(s), "4. 2.0.0")
}

expect {
    e = update(init(0), 1, "explain ^1.2.3 || ~2.0.0")
    e.ok and List.contains(lines(e), "Alternatives: 2")
}

expect {
    d = update(init(0), 1, "diff 1.2.3 2.0.0")
    d.ok and List.contains(lines(d), "Change class: major") and List.contains(lines(d), "Order: 1.2.3 < 2.0.0 (upgrade)")
}

expect {
    i = update(init(0), 1, "intersect ^1.2.0 -- ~1.2.3 -- 1.2.0 1.2.5 1.3.0")
    i.ok and List.contains(lines(i), "Overlap (1): 1.2.5")
}

expect {
    m0 = update(init(0), 1, "example")
    m1 = update(m0, 1, "save prod")
    m2 = update(m1, 1, "pin")
    snap = snapshot(m2)
    restored = restore(snap)
    rec = records(m2)
    snapshot(m0) == example_query
    and Str.starts_with(snap, "{")
    and restored == m2
    and Str.contains(rec, "\"workspace_schema\":\"id.workspace/v1\"")
    and Str.contains(rec, "\"persistence_hint\":\"pinned_permanent\"")
    and Str.contains(rec, "\"graph_proposal\":")
    and Str.contains(records(init(0)), "\"persistence_hint\":\"ephemeral\"")
    and restore("{bad") == init(0)
}

# Regression (F5): U64::MAX ws_rev snapshot restores cleanly and pin does not overflow.
expect {
    m = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"semver-range\",\"query\":\"\",\"expression\":\"\",\"highest\":\"\",\"results\":[],\"extra_lines\":[],\"message\":\"\",\"ok\":true,\"saved\":[],\"pinned\":false,\"ws_rev\":18446744073709551615,\"presets\":[],\"history\":[]}")
    after = update(m, 1, "pin")
    m.ws_rev == 0
    and after.ok
    and after.pinned
    and after.ws_rev == 1
    and bump_ws({ ..m, ws_rev: 18446744073709551615 }, "pin").ws_rev == 18446744073709551615
}

# Regression: explain_branch classifies all 6 SemVer branch kinds distinctly.
expect {
    e = update(init(0), 1, "explain ^1.2.3 || ~1.2 || >=1.0.0 <2.0.0 || 1.0.0 - 2.0.0 || 1.2.x || 2.0.0")
    ls = lines(e)
    e.ok
    and List.contains(ls, "Alternatives: 6")
    and List.contains(ls, "Branch 1: Caret ^1.2.3: compatible with left-most non-zero")
    and List.contains(ls, "Branch 2: Tilde ~1.2: patch-level updates")
    and List.contains(ls, "Branch 3: Comparator >=1.0.0 <2.0.0: all bounds must hold")
    and List.contains(ls, "Branch 4: Hyphen 1.0.0 - 2.0.0: inclusive bounds")
    and List.contains(ls, "Branch 5: Wildcard 1.2.x: fixed prefix match")
    and List.contains(ls, "Branch 6: Exact 2.0.0: exact SemVer precedence")
}

# Regression: 1-hop nested load is rejected immediately at depth > 0.
expect {
    m = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"semver-range\",\"query\":\"\",\"expression\":\"\",\"highest\":\"\",\"results\":[],\"extra_lines\":[],\"message\":\"\",\"ok\":true,\"saved\":[],\"pinned\":false,\"ws_rev\":1,\"presets\":[{\"name\":\"hop1\",\"command\":\"load hop2\"},{\"name\":\"hop2\",\"command\":\"example\"}],\"history\":[]}")
    after = update(m, 1, "load hop1")
    !after.ok and after.message == "Nested load is not allowed."
}

# Regression: restore_json rejects raw C1 (0xC2 0x85) and DEL (0x7F) control bytes.
expect {
    c1 = Str.from_utf8_lossy([194, 133])
    del = Str.from_utf8_lossy([127])
    prefix = "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"semver-range\",\"query\":\"\",\"expression\":\"\",\"highest\":\"\",\"results\":[],\"extra_lines\":[],\"message\":\"ok"
    suffix = "\",\"ok\":true,\"saved\":[],\"pinned\":true,\"ws_rev\":1,\"presets\":[],\"history\":[]}"
    s1 = Str.concat(prefix, Str.concat(c1, suffix))
    s2 = Str.concat(prefix, Str.concat(del, suffix))
    restore(s1) == init(0) and restore(s2) == init(0)
}

## ---- Arcade Challenge Oracles -----------------------------------------------

# Win to completion via the verbatim Buttons row, then escalate with next.
expect {
    m0 = update(init(0), 1, "play")
    won = update(m0, 1, "answer 1.9.9")
    m2 = update(won, 1, "next")
    Str.contains(stdio_view(init(0)), "Buttons: play | example")
    and Str.contains(stdio_view(m0), "Buttons: answer 1.3.9 | answer 1.4.0 | answer 1.9.9 | answer 2.0.0 | answer none | hint | give-up")
    and Str.contains(view(m0), "GOAL:")
    and Str.contains(view(m0), "DANGER:")
    and m0.challenge_range == "^1.4.0" and m0.attempts == 3
    and won.phase == "won" and won.score == 100 and won.wins == 1 and grade(won) == "S"
    and Str.contains(stdio_view(won), "Buttons: next | example")
    and m2.phase == "playing" and m2.round == 2 and m2.challenge_range == "~1.2.3"
}

# Lose to completion (3 wrong answers), then retry gets a fresh challenge.
expect {
    m0 = update(init(0), 1, "play")
    m1 = update(m0, 1, "answer 1.4.0")
    m2 = update(m1, 1, "answer 2.0.0")
    lost = update(m2, 1, "answer none")
    retry = update(lost, 1, "retry")
    won = update(retry, 1, "answer none")
    m1.attempts == 2 and m1.debt == 25
    and lost.phase == "lost" and lost.losses == 1 and lost.debt == 75
    and Str.contains(stdio_view(lost), "Buttons: retry | example")
    and retry.phase == "playing" and retry.round == 1 and retry.challenge_range == "~5.2.0" and retry.attempts == 3
    and won.phase == "won" and won.score == 25 and won.debt == 0
}

# Escalation: attempts drop to 2 by round 4 and rewards rise.
expect {
    r1 = update(update(init(0), 1, "play"), 1, "answer 1.9.9")
    r2 = update(update(r1, 1, "next"), 1, "answer 1.2.9")
    r3 = update(update(r2, 1, "next"), 1, "answer 0.2.9")
    r4 = update(r3, 1, "next")
    r2.score == 225 and r3.score == 375
    and r4.round == 4 and r4.attempts == 2 and reward_for(r4.round) == 175
}

# Seed varies the opening challenge; seed 0 keeps the legacy first round.
expect {
    a = update(init(0), 1, "play")
    b = update(init(1), 1, "play")
    a.challenge_range == "^1.4.0" and b.challenge_range == "~1.2.3" and a.candidates != b.candidates
}

# Hints are capped and costly; debt and hint count survive reset.
expect {
    m0 = update(init(0), 1, "play")
    h1 = update(m0, 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "hint")
    reset = update(h2, 1, "reset")
    won = update(reset, 1, "answer 1.9.9")
    h1.debt == 30 and Str.contains(h1.message, "2 of 4 candidates match")
    and h2.debt == 60 and Str.contains(h2.message, "1.3.9 is not the answer")
    and !h3.ok and h3.debt == 60 and h3.hints_used == 2
    and reset.phase == "playing" and reset.debt == 60 and reset.hints_used == 2 and reset.challenge_range == "^1.4.0"
    and won.phase == "won" and won.score == 40 and won.debt == 0
}

# Oracle locked mid-round; invalid input is loud and consumes nothing;
# verbs are canonicalised (case/aliases) but extra words are rejected.
expect {
    m0 = update(init(0), 1, "PLAY")
    locked = update(m0, 1, "check ^1.4.0 -- 1.3.9 1.4.0 1.9.9 2.0.0")
    locked_example = update(m0, 1, "example")
    extra = update(m0, 1, "answer 1.9.9 please")
    unknown = update(m0, 1, "bogus")
    not_candidate = update(m0, 1, "answer 9.9.9")
    play_extra = update(init(0), 1, "play now")
    won = update(m0, 1, "GUESS 1.9.9")
    m0.phase == "playing"
    and !locked.ok and locked.attempts == 3 and locked.score == 0 and locked.debt == 0
    and !locked_example.ok and locked_example.attempts == 3
    and !extra.ok and extra.attempts == 3 and extra.phase == "playing"
    and !unknown.ok and Str.contains(unknown.message, "ERROR:")
    and !not_candidate.ok and not_candidate.attempts == 3 and not_candidate.debt == 0
    and !play_extra.ok and play_extra.phase == "idle"
    and won.phase == "won"
}

# Legacy snapshots (plain rows and pre-game JSON) still restore.
expect {
    legacy = restore("check ^1.2.3 -- 1.2.3 1.9.0 2.0.0\ncheck ~1.2.3 -- 1.2.2 1.2.8")
    old_json = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"semver-range\",\"query\":\"check ^1.2.3 -- 1.2.3 1.9.0 2.0.0\",\"expression\":\"^1.2.3\",\"highest\":\"1.9.0\",\"results\":[\"1.2.3: match\"],\"extra_lines\":[],\"message\":\"Range checked.\",\"ok\":true,\"saved\":[],\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[]}")
    legacy.highest == "1.9.0" and List.len(legacy.saved) == 1 and legacy.phase == "idle"
    and old_json.highest == "1.9.0" and old_json.phase == "idle" and old_json.score == 0
}

# Mid-round snapshot round-trips; forged game fields are bounded/recomputed.
expect {
    m = update(update(init(0), 1, "play"), 1, "hint")
    forged = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"semver-range\",\"query\":\"\",\"expression\":\"\",\"highest\":\"\",\"results\":[],\"extra_lines\":[],\"message\":\"x\",\"ok\":true,\"saved\":[],\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[],\"seed\":0,\"round\":1,\"variant\":0,\"phase\":\"playing\",\"challenge_range\":\"^1.4.0\",\"candidates\":[\"1.3.9\",\"1.4.0\",\"1.9.9\",\"2.0.0\"],\"attempts\":99,\"hints_used\":99,\"score\":999999,\"debt\":0,\"wins\":0,\"losses\":0}")
    bad_range = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"semver-range\",\"query\":\"\",\"expression\":\"\",\"highest\":\"\",\"results\":[],\"extra_lines\":[],\"message\":\"x\",\"ok\":true,\"saved\":[],\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[],\"seed\":0,\"round\":1,\"variant\":0,\"phase\":\"playing\",\"challenge_range\":\"bogus!!\",\"candidates\":[\"1.0.0\",\"2.0.0\"],\"attempts\":3,\"hints_used\":0,\"score\":0,\"debt\":0,\"wins\":0,\"losses\":0}")
    restore(snapshot(m)) == m
    and forged.score == 0 and forged.attempts == 3 and forged.hints_used == 2 and forged.answer == "1.9.9"
    and bad_range.phase == "idle" and bad_range.answer == ""
}
