import kit.Commands
import kit.Panel
import semver.Semver
import semver.VersionRange
import json.JsonText
import graph.Graph
import lib.Line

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
}

app_id = "semver-range"
title = "SemVer Range Calculator"
help = "Enter check RANGE -- VERSION..., sort V1 V2..., explain RANGE, diff V1 V2, intersect R1 -- R2 [-- V...], save [name], load 1|name, presets, unsave name, clear-saved, history, pin, unpin, example or reset."
example_query = "check ^1.2.3 -- 1.2.3 1.9.0 2.0.0"
maximum_line : U64
maximum_line = 2048

max_presets : U64
max_presets = 16

max_history : U64
max_history = 16

init : U64 -> Model
init = |_seed| {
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
        invalid(model, help)
    }
}

load_cmd : Model, List(Str), U64 -> Model
load_cmd = |model, words, depth| {
    if List.len(words) != 2 {
        invalid(model, help)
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

apply_cmd : Model, List(Str), U64 -> Model
apply_cmd = |model, words, depth| match Commands.arg(words, 0) {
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
    _ => invalid(model, help)
}

run_raw : Model, Str, U64 -> Model
run_raw = |model, raw, depth| if has_disallowed_control(raw) {
    invalid(model, "Remove invisible control characters and retry.")
} else {
    parsed = match Commands.read(raw, maximum_line) {
        TooLong => Err(invalid(model, "Use at most 2048 UTF-8 bytes in one command."))
        Multiline => Err(invalid(model, Commands.multiline_message))
        Help => Err({ ..model, ok: Bool.True, message: help })
        Reset => Err(init(0))
        Example => Ok(["check", "^1.2.3", "--", "1.2.3", "1.9.0", "2.0.0"])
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
    List.concat(current, List.concat(["Saved queries:"], if List.is_empty(history) { ["None"] } else { history }))
}

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| Panel.with_help(panel(model), "Compare versions against a range")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

wants : Model -> Str
wants = |_model| "{}"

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
    Graph.workspace_proposal({ app_id, snapshot: snapshot_body(model), persistence_hint: persistence_hint(model), rev: effective_rev(model), pinned: model.pinned, presets: model.presets })

records : Model -> Str
records = |model| {
    "{\"app_id\":${Line.json_quote(app_id)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"lines\":${json_str_list(lines(model))},\"workspace_schema\":\"id.workspace/v1\",\"persistence_hint\":${Line.json_quote(persistence_hint(model))},\"workspace_export\":${workspace_export_str(model)},\"graph_proposal\":${Line.json_quote(graph_proposal_str(model))}}"
}

## ---- Dual-Mode Snapshot / Restore -------------------------------------------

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
snapshot_body = |model| {
    if !has_ws(model) {
        if model.query == "" { "" } else { Str.join_with(List.concat([model.query], model.saved), "\n") }
    } else {
        "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":${Line.json_quote(app_id)},\"query\":${Line.json_quote(model.query)},\"expression\":${Line.json_quote(model.expression)},\"highest\":${Line.json_quote(model.highest)},\"results\":${json_str_list(model.results)},\"extra_lines\":${json_str_list(model.extra_lines)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"saved\":${json_str_list(model.saved)},\"pinned\":${json_bool_str(model.pinned)},\"ws_rev\":${model.ws_rev.to_str()},\"presets\":${json_presets(model.presets)},\"history\":${json_str_list(model.ws_history)}}"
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
        ok_val = value_of(ms, "ok") != "false"
        pinned = value_of(ms, "pinned") == "true"
        ws_rev = match parse_u64_18(Str.to_utf8(value_of(ms, "ws_rev")), 0, 0) {
            Ok(n) if n <= 999999999999999999 => n
            _ => 0
        }
        saved = field_items(ms, "saved", 5)
        presets = plain_presets_loop(split_json_arr(value_of(ms, "presets")), 0, [])
        ws_history = field_items(ms, "history", max_history)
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

restore_body : Str -> Model
restore_body = |text| {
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
    !invalid_candidate.ok and !unsupported.ok and snapshot_body(valid) == snapshot_body(invalid_candidate) and lines(valid) == lines(unsupported)
}

expect {
    original = update(update(init(0), 1, "example"), 1, "save")
    changed = update(original, 1, "check ~1.2 -- 1.2.7 1.3.0")
    restored = restore_body(snapshot_body(changed))
    loaded = update(restored, 1, "load 1")
    restored == changed and view(restored) == view(changed) and loaded.highest == "1.9.0"
        and snapshot_body(update(loaded, 1, "reset")) == "" and List.is_empty(update(loaded, 1, "clear-saved").saved)
}

expect {
    original = update(init(0), 1, "example")
    original == restore_body(snapshot_body(original)) and Str.contains(records(original), app_id)
        and Str.contains(stdio_view(original), "Highest: 1.9.0") and wants(original) == "{}"
}

expect {
    valid = update(init(0), 1, "example")
    contaminated = Str.concat("check 1.x -- 1.2.", Str.concat(Str.from_utf8_lossy([0]), "3"))
    rejected = update(valid, 1, contaminated)
    !rejected.ok and snapshot_body(rejected) == snapshot_body(valid)
        and rejected.message == "Remove invisible control characters and retry."
}

expect {
    valid = update(init(0), 1, "example")
    c1 = Str.from_utf8_lossy([194, 133])
    contaminated = Str.concat("check 1.x -- 1.2.", Str.concat(c1, "3"))
    rejected = update(valid, 1, contaminated)
    !rejected.ok and snapshot_body(rejected) == snapshot_body(valid)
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
    snap = snapshot_body(m2)
    restored = restore_body(snap)
    rec = records(m2)
    snapshot_body(m0) == example_query
    and Str.starts_with(snap, "{")
    and restored == m2
    and Str.contains(rec, "\"workspace_schema\":\"id.workspace/v1\"")
    and Str.contains(rec, "\"persistence_hint\":\"pinned_permanent\"")
    and Str.contains(rec, "\"graph_proposal\":")
    and Str.contains(records(init(0)), "\"persistence_hint\":\"ephemeral\"")
    and restore_body("{bad") == init(0)
}

# Regression (F5): U64::MAX ws_rev snapshot restores cleanly and pin does not overflow.
expect {
    m = restore_body("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"semver-range\",\"query\":\"\",\"expression\":\"\",\"highest\":\"\",\"results\":[],\"extra_lines\":[],\"message\":\"\",\"ok\":true,\"saved\":[],\"pinned\":false,\"ws_rev\":18446744073709551615,\"presets\":[],\"history\":[]}")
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
    m = restore_body("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"semver-range\",\"query\":\"\",\"expression\":\"\",\"highest\":\"\",\"results\":[],\"extra_lines\":[],\"message\":\"\",\"ok\":true,\"saved\":[],\"pinned\":false,\"ws_rev\":1,\"presets\":[{\"name\":\"hop1\",\"command\":\"load hop2\"},{\"name\":\"hop2\",\"command\":\"example\"}],\"history\":[]}")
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
    restore_body(s1) == init(0) and restore_body(s2) == init(0)
}
