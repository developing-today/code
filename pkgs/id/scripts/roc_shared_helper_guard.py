"""Refuse app copies of helpers that a shared Roc package already provides.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False``; unaccounted arguments exit
with status 2. This reads source files only and changes nothing.

Each entry below is the exact text of a helper that apps used to copy, and
the shared function that replaces it. A file under ``apps/`` that contains
one of these texts fails the check, unless ``ALLOWED`` lists that file and
helper with the reason it cannot move yet. Rename or reformat a copy and it
is no longer caught, so this guards against pasting a known helper back in,
not against every duplicate; ``roc_helper_census.py`` finds those.
"""

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

CANON = {
    "bytes_to_str_bs": (
        'bytes_to_str = |bs| match Str.from_utf8(bs) {\n    Ok(s) => s\n    Err(_) => ""\n}\n',
        "RocText.text_of",
    ),
    "byte_at_idx": (
        "byte_at = |bytes, idx| List.get(bytes, idx) ?? 0\n",
        "RocText.byte_at",
    ),
    "byte_at_index": (
        "byte_at = |bytes, index| List.get(bytes, index) ?? 0\n",
        "RocText.byte_at",
    ),
    "list_holds": (
        "holds = |list, value| List.any(list, |x| x == value)\n",
        "List.contains",
    ),
    "json_u64_or_alias": (
        "json_u64_or = |obj, key, fallback| RocJson.get_digits_u64_or(obj, key, 19, fallback)\n",
        "RocJson.get_digits_u64_or",
    ),
    "json_str_field_alias": (
        'str_field = |val, key| RocJson.get_string_or(val, key, "")\n',
        "RocJson.get_string_or",
    ),
    "campaign_save_prev": (
        "save_prev = |m| { ..m,\n    prev_level: m.game_level,\n    prev_score: m.game_score,\n    prev_lives: m.game_lives,\n    prev_tries: m.game_tries,\n    prev_pick: m.game_pick,\n    prev_hints: m.game_hints,\n    prev_streak: m.game_streak,\n    prev_status: m.game_status,\n    has_prev: Bool.True,\n}\n",
        "Campaign.save_prev",
    ),
    "campaign_game_text": (
        'game_text = |m| {\n    prev_flag = if m.has_prev { "1" } else { "0" }\n    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag}"\n}\n',
        "Campaign.text",
    ),
    "campaign_split_game": (
        'split_game = |text| {\n    nl_parts = Str.split_on(text, "\\ngame ")\n    sp_parts = Str.split_on(text, " game ")\n    if List.len(nl_parts) == 2 {\n        { base: Commands.arg(nl_parts, 0), game_words: Str.split_on("game ${Commands.arg(nl_parts, 1)}", " ") }\n    } else if Str.starts_with(text, "game ") {\n        { base: "", game_words: Str.split_on(text, " ") }\n    } else if List.len(sp_parts) == 2 {\n        { base: Commands.arg(sp_parts, 0), game_words: Str.split_on("game ${Commands.arg(sp_parts, 1)}", " ") }\n    } else {\n        { base: text, game_words: [] }\n    }\n}\n',
        "Campaign.split",
    ),
    "json_field_2": (
        "field = |value, key|\n    match RocJson.get(value, key) {\n        Ok(found) => found\n        Err(_) => RocJson.Null\n    }\n",
        "RocJson.get_or_null",
    ),
    "pointer_click": (
        'click : Str, U64, U64 -> Str\nclick = |button, x, y| "{\\"type\\":\\"pointer\\",\\"event\\":\\"release\\",\\"button\\":\\"${button}\\",\\"is_click\\":true,\\"x\\":${x.to_str()},\\"y\\":${y.to_str()}}"\n',
        "Pointer.click",
    ),
    "json_strings_field": (
        "strings_field = |json, key| match RocJson.as_array(RocJson.get_or_null(json, key)) { Ok(values) => List.map(values, string_value) Err(_) => [] }\n",
        "RocJson.get_strings_or",
    ),
    "json_string_value": (
        'string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }\n',
        "RocJson.as_string_or",
    ),
    "json_encode": (
        'encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }\n',
        "RocJson.encode_or",
    ),
    "json_field": (
        "field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }\n",
        "RocJson.get_or_null",
    ),
    "json_string_field": (
        "string_field = |json, key| string_value(field(json, key))\n",
        "RocJson.get_string_or",
    ),
    "json_bool_field": (
        "bool_field = |json, key| match RocJson.as_bool(field(json, key)) { Ok(value) => value Err(_) => Bool.False }\n",
        "RocJson.get_bool_or",
    ),
    "json_number_field": (
        "number_field = |json, key| number_value(field(json, key))\n",
        "RocJson.get_number_u64_or",
    ),
    "json_has_numeric_field": (
        "has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {\n    Ok(text) => match U64.from_str(text) { Ok(_) => Bool.True Err(_) => Bool.False }\n    Err(_) => Bool.False\n}\n",
        "RocJson.has_number_u64",
    ),
    "pad_right_1": (
        "pad_right : Str, U64 -> Str\npad_right = |s, target| {\n    len = List.len(Str.to_utf8(s))\n    if len >= target {\n        s\n    } else {\n        spaces = List.repeat(32, target - len)\n        match Str.from_utf8(List.concat(Str.to_utf8(s), spaces)) {\n            Ok(out) => out\n            Err(_) => s\n        }\n    }\n}\n",
        "RocText.pad_right",
    ),
    "pad_right_2": (
        'pad_right : Str, U64 -> Str\npad_right = |s, target| {\n    cur = List.len(Str.to_utf8(s))\n    if cur >= target {\n        s\n    } else {\n        Str.concat(s, match Str.from_utf8(List.repeat(32.U8, target - cur)) {\n            Ok(sp) => sp\n            Err(_) => ""\n        })\n    }\n}\n',
        "RocText.pad_right",
    ),
    "pad_right_3": (
        'pad_right : Str, U64 -> Str\npad_right = |s, width| {\n    len = List.len(Str.to_utf8(s))\n    if len >= width {\n        s\n    } else {\n        spaces = match Str.from_utf8(List.repeat(32, width - len)) {\n            Ok(sp) => sp\n            Err(_) => ""\n        }\n        "${s}${spaces}"\n    }\n}\n',
        "RocText.pad_right",
    ),
    "pad_right_4": (
        'pad_right : Str, U64 -> Str\npad_right = |text, width| {\n    len = List.len(Str.to_utf8(text))\n    if len >= width {\n        text\n    } else {\n        pad = List.fold(List.repeat(" ", width - len), "", |acc, sp| "${acc}${sp}")\n        "${text}${pad}"\n    }\n}\n',
        "RocText.pad_right",
    ),
    "pad_right_5": (
        'pad_right : Str, U64 -> Str\npad_right = |text, width| {\n    len = List.len(Str.to_utf8(text))\n    if len >= width {\n        text\n    } else {\n        pad = Str.repeat(" ", width - len)\n        "${text}${pad}"\n    }\n}\n',
        "RocText.pad_right",
    ),
    "pad_right_6": (
        'pad_right : Str, U64 -> Str\npad_right = |s, width| {\n    len = Str.count_utf8_bytes(s)\n    if len >= width { s } else { "${s}${repeat_str(" ", width - len)}" }\n}\n',
        "RocText.pad_right",
    ),
    "pad_zero": (
        'pad : U64, U64 -> Str\npad = |n, count| {\n    text = n.to_str()\n    short = count - List.len(Str.to_utf8(text))\n    zeros = RocText.text_of(List.drop_last(twenty_zeros, 20 - short))\n    "${zeros}${text}"\n}\n',
        "RocText.zero_pad",
    ),
    "pad_zero_2": (
        'pad : U64, U64 -> Str\npad = |n, width| {\n    text = n.to_str()\n    short = width - List.len(Str.to_utf8(text))\n    zeros = RocText.text_of(List.drop_last(twenty_zeros, 20 - short))\n    "${zeros}${text}"\n}\n',
        "RocText.zero_pad",
    ),
    "pad_left": (
        'pad_left : Str, U64 -> Str\npad_left = |text, width| {\n    len = List.len(Str.to_utf8(text))\n    if len >= width { text } else { "${Str.join_with(List.repeat(" ", width - len), "")}${text}" }\n}\n',
        "RocText.pad_left",
    ),
    "pad_left_2": (
        'pad_left : Str, U64 -> Str\npad_left = |text, width| {\n    len = Str.count_utf8_bytes(text)\n    if len >= width { text } else { "${Str.join_with(List.repeat(" ", width - len), "")}${text}" }\n}\n',
        "RocText.pad_left",
    ),
    "pad_spaces": (
        'pad : Str, U64 -> Str\npad = |text, width| {\n    n = List.len(Str.to_utf8(text))\n    if n >= width { text } else { "${spaces(width - n)}${text}" }\n}\n',
        "RocText.pad_left",
    ),
    "rng_next": (
        "rng_next : U64 -> U64\nrng_next = |state| {\n    s = if state == 0 { 88172645463325252 } else { state }\n    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))\n    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))\n    U64.bitwise_xor(b, U64.shl_wrap(b, 17))\n}\n",
        "Rng.step",
    ),
    "tail_after_first_space": (
        'tail_after_first_space : Str -> Str\ntail_after_first_space = |s| {\n    bytes = Str.to_utf8(s)\n    len = List.len(bytes)\n    i0 = skip_spaces(bytes, 0, len)\n    i1 = skip_non_spaces(bytes, i0, len)\n    i2 = skip_spaces(bytes, i1, len)\n    if i2 >= len {\n        ""\n    } else {\n        RocText.text_of(List.sublist(bytes, { start: i2, len: len - i2 }))\n    }\n}\n',
        "RocText.split_first_word(text).rest",
    ),
    "string_field": (
        'string_field : RocJson, Str -> Str\nstring_field = |value, name|\n    match RocJson.as_string(field(value, name)) {\n        Ok(text) => text\n        Err(_) => ""\n    }\n',
        'RocJson.get_string_or(value, key, "")',
    ),
    "string_field_2": (
        'string_field : RocJson, Str -> Str\nstring_field = |value, key|\n    match RocJson.as_string(field(value, key)) {\n        Ok(text) => text\n        Err(_) => ""\n    }\n',
        'RocJson.get_string_or(value, key, "")',
    ),
    "bool_field": (
        "bool_field : RocJson, Str -> Bool\nbool_field = |value, key|\n    match RocJson.as_bool(field(value, key)) {\n        Ok(b) => b\n        Err(_) => Bool.False\n    }\n",
        "RocJson.get_bool_or(value, key, Bool.False)",
    ),
    "arr_field": (
        "arr_field : RocJson, Str -> List(RocJson)\narr_field = |val, key| match RocJson.as_array(field(val, key)) {\n    Ok(xs) => xs\n    Err(_) => []\n}\n",
        "RocJson.get_array_or(value, key, [])",
    ),
    "json_strings": (
        "json_strings : List(Str) -> RocJson\njson_strings = |items| RocJson.Array(List.map(items, |text| RocJson.String(text)))\n",
        "RocJson.from_strings",
    ),
    "field": (
        "field : RocJson, Str -> RocJson\nfield = |val, key| match RocJson.get(val, key) {\n    Ok(found) => found\n    Err(_) => RocJson.Null\n}\n",
        "RocJson.get_or_null",
    ),
    "encode_ws_snapshot": (
        'encode_ws_snapshot : Str, Workspace.State -> Str\nencode_ws_snapshot = |state_cmd, ws| {\n    header = [\n        "ws1",\n        "state\\t${RocText.escape_line(state_cmd)}",\n        "caps\\t${ws.history_cap.to_str()}\\t${ws.undo_cap.to_str()}\\t${ws.next_seq.to_str()}",\n        "active\\t${RocText.escape_line(ws.active.input)}\\t${RocText.escape_line(ws.active.summary)}",\n    ]\n    preset_lines = List.map(ws.presets, |p|\n        "preset\\t${RocText.escape_line(p.name)}\\t${RocText.escape_line(p.input)}\\t${RocText.escape_line(p.summary)}")\n    history_lines = List.map(ws.history, |e|\n        "history\\t${e.seq.to_str()}\\t${RocText.escape_line(e.label)}\\t${RocText.escape_line(e.input)}\\t${RocText.escape_line(e.summary)}")\n    slot_a_lines = match ws.slot_a {\n        Empty => []\n        Pinned(e) => ["slot_a\\t${e.seq.to_str()}\\t${RocText.escape_line(e.label)}\\t${RocText.escape_line(e.input)}\\t${RocText.escape_line(e.summary)}"]\n    }\n    slot_b_lines = match ws.slot_b {\n        Empty => []\n        Pinned(e) => ["slot_b\\t${e.seq.to_str()}\\t${RocText.escape_line(e.label)}\\t${RocText.escape_line(e.input)}\\t${RocText.escape_line(e.summary)}"]\n    }\n    undo_lines = List.map(ws.undo_stack, |s|\n        "undo\\t${RocText.escape_line(s.input)}\\t${RocText.escape_line(s.summary)}")\n    redo_lines = List.map(ws.redo_stack, |s|\n        "redo\\t${RocText.escape_line(s.input)}\\t${RocText.escape_line(s.summary)}")\n    all = List.concat(\n        List.concat(header, preset_lines),\n        List.concat(\n            List.concat(history_lines, List.concat(slot_a_lines, slot_b_lines)),\n            List.concat(undo_lines, redo_lines),\n        ),\n    )\n    Str.join_with(all, "\\n")\n}\n',
        "Workspace.encode_lines",
    ),
    "decode_ws_snapshot": (
        'decode_ws_snapshot : Str -> Try(Model, [BadSnapshot])\ndecode_ws_snapshot = |text| {\n    if Str.count_utf8_bytes(text) > 65536 {\n        Err(BadSnapshot)\n    } else {\n        rows = List.drop_first(Str.split_on(text, "\\n"), 1)\n        init_acc = {\n            ok: Bool.True,\n            state_cmd: "",\n            ws: empty_workspace,\n            saw_state: Bool.False,\n            saw_caps: Bool.False,\n            saw_active: Bool.False,\n        }\n        parsed = List.fold(rows, init_acc, |acc, line| {\n            if !acc.ok {\n                acc\n            } else {\n                cols = Str.split_on(line, "\\t")\n                tag = arg(cols, 0)\n                if tag == "state" and List.len(cols) == 2 {\n                    match RocText.unescape_line(arg(cols, 1)) {\n                        Ok(cmd) => { ..acc, state_cmd: cmd, saw_state: Bool.True }\n                        Err(_) => { ..acc, ok: Bool.False }\n                    }\n                } else if tag == "caps" and List.len(cols) == 4 {\n                    match (parse_u64(arg(cols, 1)), parse_u64(arg(cols, 2)), parse_u64(arg(cols, 3))) {\n                        (Ok(hcap), Ok(ucap), Ok(nseq)) => {\n                            ws = acc.ws\n                            { ..acc, ws: { ..ws, history_cap: hcap, undo_cap: ucap, next_seq: nseq }, saw_caps: Bool.True }\n                        }\n                        _ => { ..acc, ok: Bool.False }\n                    }\n                } else if tag == "active" and List.len(cols) == 3 {\n                    match (RocText.unescape_line(arg(cols, 1)), RocText.unescape_line(arg(cols, 2))) {\n                        (Ok(inp), Ok(sum)) => {\n                            ws = acc.ws\n                            { ..acc, ws: { ..ws, active: { input: inp, summary: sum } }, saw_active: Bool.True }\n                        }\n                        _ => { ..acc, ok: Bool.False }\n                    }\n                } else if tag == "preset" and List.len(cols) == 4 {\n                    match (RocText.unescape_line(arg(cols, 1)), RocText.unescape_line(arg(cols, 2)), RocText.unescape_line(arg(cols, 3))) {\n                        (Ok(name), Ok(inp), Ok(sum)) => {\n                            ws = acc.ws\n                            { ..acc, ws: { ..ws, presets: List.append(ws.presets, { name, input: inp, summary: sum }) } }\n                        }\n                        _ => { ..acc, ok: Bool.False }\n                    }\n                } else if (tag == "history" or tag == "slot_a" or tag == "slot_b") and List.len(cols) == 5 {\n                    match (parse_u64(arg(cols, 1)), RocText.unescape_line(arg(cols, 2)), RocText.unescape_line(arg(cols, 3)), RocText.unescape_line(arg(cols, 4))) {\n                        (Ok(seq), Ok(lbl), Ok(inp), Ok(sum)) => {\n                            entry = { seq, label: lbl, input: inp, summary: sum }\n                            ws = acc.ws\n                            next_ws = if tag == "history" {\n                                { ..ws, history: List.append(ws.history, entry) }\n                            } else if tag == "slot_a" {\n                                { ..ws, slot_a: Pinned(entry) }\n                            } else {\n                                { ..ws, slot_b: Pinned(entry) }\n                            }\n                            { ..acc, ws: next_ws }\n                        }\n                        _ => { ..acc, ok: Bool.False }\n                    }\n                } else if (tag == "undo" or tag == "redo") and List.len(cols) == 3 {\n                    match (RocText.unescape_line(arg(cols, 1)), RocText.unescape_line(arg(cols, 2))) {\n                        (Ok(inp), Ok(sum)) => {\n                            snap = { input: inp, summary: sum }\n                            ws = acc.ws\n                            next_ws = if tag == "undo" {\n                                { ..ws, undo_stack: List.append(ws.undo_stack, snap) }\n                            } else {\n                                { ..ws, redo_stack: List.append(ws.redo_stack, snap) }\n                            }\n                            { ..acc, ws: next_ws }\n                        }\n                        _ => { ..acc, ok: Bool.False }\n                    }\n                } else {\n                    { ..acc, ok: Bool.False }\n                }\n            }\n        })\n        if !parsed.ok or !parsed.saw_state or !parsed.saw_caps or !parsed.saw_active {\n            Err(BadSnapshot)\n        } else {\n            match apply_domain_only(init(0), parsed.state_cmd) {\n                Ok(domain) => Ok({ ..domain, workspace: parsed.ws })\n                Err(_) => Err(BadSnapshot)\n            }\n        }\n    }\n}\n',
        "Workspace.decode_lines",
    ),
    "handle_export": (
        'handle_export : Model, List(Str) -> Model\nhandle_export = |model, words| {\n    if List.len(words) != 2 {\n        { ..model, ok: Bool.False, extra_lines: [], message: "Use export csv, export md, export json, or export graph." }\n    } else {\n        match arg(words, 1) {\n            "csv" => {\n                out = Workspace.to_csv(model.workspace)\n                { ..model, ok: Bool.True, extra_lines: Str.split_on(out, "\\n"), message: "Exported workspace as CSV." }\n            }\n            "md" => {\n                out = Workspace.to_markdown(model.workspace)\n                { ..model, ok: Bool.True, extra_lines: Str.split_on(out, "\\n"), message: "Exported workspace as Markdown." }\n            }\n            "json" => {\n                out = Workspace.to_json(model.workspace)\n                { ..model, ok: Bool.True, extra_lines: Str.split_on(out, "\\n"), message: "Exported workspace as JSON." }\n            }\n            "graph" => {\n                out = Workspace.to_graph_records(model.workspace, app_id)\n                rows = if out == "" { ["(no graph records)"] } else { Str.split_on(out, "\\n") }\n                { ..model, ok: Bool.True, extra_lines: rows, message: "Exported workspace as ID-graph records." }\n            }\n            _ => { ..model, ok: Bool.False, extra_lines: [], message: "Use export csv, export md, export json, or export graph." }\n        }\n    }\n}\n',
        "WorkspaceCommands.export",
    ),
    "handle_history": (
        'handle_history : Model, List(Str) -> Model\nhandle_history = |model, words| {\n    if List.len(words) == 1 {\n        recent = Workspace.recent_entries(model.workspace)\n        if List.is_empty(recent) {\n            { ..model, ok: Bool.True, extra_lines: ["No history entries."], message: "Run a calculation to record history." }\n        } else {\n            rows = List.map(recent, |e| "#${U64.to_str(e.seq)} ${e.input} -> ${e.summary}")\n            { ..model, ok: Bool.True, extra_lines: rows, message: "${U64.to_str(List.len(recent))} history entry(ies), newest first." }\n        }\n    } else if List.len(words) == 2 and arg(words, 1) == "clear" {\n        workspace = Workspace.clear_history(model.workspace)\n        { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Cleared history." }\n    } else {\n        { ..model, ok: Bool.False, extra_lines: [], message: "Use history or history clear." }\n    }\n}\n',
        "WorkspaceCommands.history",
    ),
    "handle_presets": (
        'handle_presets : Model, List(Str) -> Model\nhandle_presets = |model, words| {\n    if List.len(words) != 1 {\n        { ..model, ok: Bool.False, extra_lines: [], message: "Use presets with no arguments." }\n    } else {\n        saved = Workspace.list_presets(model.workspace)\n        if List.is_empty(saved) {\n            { ..model, ok: Bool.True, extra_lines: ["No saved presets."], message: "Use preset save <name> to save the current calculation." }\n        } else {\n            rows = List.map(saved, |p| "${p.name}: ${p.input} -> ${p.summary}")\n            { ..model, ok: Bool.True, extra_lines: rows, message: "${U64.to_str(List.len(saved))} saved preset(s)." }\n        }\n    }\n}\n',
        "WorkspaceCommands.presets",
    ),
    "handle_undo": (
        'handle_undo : Model, List(Str) -> Model\nhandle_undo = |model, words| {\n    if List.len(words) != 1 {\n        { ..model, ok: Bool.False, extra_lines: [], message: "Use undo with no arguments." }\n    } else {\n        match Workspace.undo(model.workspace) {\n            Err(NothingToUndo) => { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to undo." }\n            Ok(workspace) => {\n                msg = if workspace.active.input == "" { "Undid to empty state." } else { "Undid to ${workspace.active.input}." }\n                apply_workspace_snapshot(model, workspace, msg)\n            }\n        }\n    }\n}\n',
        "WorkspaceCommands.undo",
    ),
    "handle_redo": (
        'handle_redo : Model, List(Str) -> Model\nhandle_redo = |model, words| {\n    if List.len(words) != 1 {\n        { ..model, ok: Bool.False, extra_lines: [], message: "Use redo with no arguments." }\n    } else {\n        match Workspace.redo(model.workspace) {\n            Err(NothingToRedo) => { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to redo." }\n            Ok(workspace) => {\n                msg = if workspace.active.input == "" { "Redid to empty state." } else { "Redid to ${workspace.active.input}." }\n                apply_workspace_snapshot(model, workspace, msg)\n            }\n        }\n    }\n}\n',
        "WorkspaceCommands.redo",
    ),
    "is_empty_ws": (
        'is_empty_ws : Workspace.State -> Bool\nis_empty_ws = |ws| {\n    ws.active.input == "" and\n    ws.active.summary == "" and\n    List.is_empty(ws.presets) and\n    List.is_empty(ws.history) and\n    ws.next_seq == 1 and\n    ws.slot_a == Empty and\n    ws.slot_b == Empty and\n    List.is_empty(ws.undo_stack) and\n    List.is_empty(ws.redo_stack) and\n    ws.history_cap == Workspace.default_history_cap and\n    ws.undo_cap == Workspace.default_undo_cap\n}\n',
        "Workspace.is_pristine",
    ),
    "graph_proposal_str": (
        'graph_proposal_str : Model -> Str\ngraph_proposal_str = |model| {\n    hint = persistence_hint(model)\n    rev = effective_rev(model)\n    base_ops = [\n        Document("id.workspace/v1:${app_id}:active", snapshot(model)),\n        TextProperty("$0", "schema", "id.workspace/v1"),\n        TextProperty("$0", "app_id", app_id),\n        TextProperty("$0", "persistence_hint", hint),\n        IntProperty("$0", "rev", rev.to_i64_wrap()),\n        BoolProperty("$0", "pinned", model.pinned),\n    ]\n    preset_ops = List.fold(model.presets, [], |acc, p| {\n        label = "id.workspace/v1:${app_id}:preset:${p.name}"\n        List.concat(acc, [\n            Document(label, p.command),\n            Link("$0", "has_preset", label, p.name, Bool.False),\n        ])\n    })\n    match Graph.plan_with_limits(List.concat(base_ops, preset_ops), { operations: 64, bytes: 65536 }) {\n        Ok(text) => text\n        Err(_) => "{\\"operations\\":[]}"\n    }\n}\n',
        "Graph.workspace_proposal",
    ),
    "sha256_hex": (
        "sha256_hex : List(U8) -> Str\nsha256_hex = |bytes| {\n    hs = sha_blocks(sha_h0, sha_pad(bytes), 0)\n    RocText.text_of(List.fold(hs, [], |acc, w| List.concat(acc, word_hex(w))))\n}\n",
        "Sha256.hash_bytes",
    ),
    "ascii_lower": (
        "ascii_lower : Str -> Str\nascii_lower = |s|\n    RocText.text_of(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))\n",
        "RocText.lowercase",
    ),
    "ascii_lower_2": (
        "ascii_lower : Str -> Str\nascii_lower = |s| {\n    bytes = List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })\n    match Str.from_utf8(bytes) {\n        Ok(out) => out\n        Err(_) => s\n    }\n}\n",
        "RocText.lowercase",
    ),
    "ascii_lower_3": (
        "ascii_lower : Str -> Str\nascii_lower = |s| {\n    lowered = List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })\n    match Str.from_utf8(lowered) {\n        Ok(out) => out\n        Err(_) => s\n    }\n}\n",
        "RocText.lowercase",
    ),
    "split_first_word": (
        'split_first_word : Str -> { first : Str, rest : Str }\nsplit_first_word = |s| {\n    bytes = Str.to_utf8(s)\n    len = List.len(bytes)\n    i0 = skip_spaces(bytes, 0, len)\n    i1 = skip_non_spaces(bytes, i0, len)\n    first = if i1 > i0 { RocText.text_of(List.sublist(bytes, { start: i0, len: i1 - i0 })) } else { "" }\n    i2 = skip_spaces(bytes, i1, len)\n    rest = if i2 < len { RocText.text_of(List.sublist(bytes, { start: i2, len: len - i2 })) } else { "" }\n    { first: first, rest: rest }\n}\n',
        "RocText.split_first_word",
    ),
    "set_at": (
        "set_at : List(U64), U64, U64 -> List(U64)\nset_at = |counts, index, value|\n    match List.set(counts, index, value) {\n        Ok(updated) => updated\n        Err(_) => counts\n    }\n",
        "RocList.replace_at",
    ),
    "set_at_2": (
        "set_at : List(U64), U64, U64 -> List(U64)\nset_at = |list, i, v| match List.set(list, i, v) {\n    Ok(next) => next\n    Err(_) => list\n}\n",
        "RocList.replace_at",
    ),
    "set_at_3": (
        "set_at : List(a), U64, a -> List(a)\nset_at = |items, index, item| List.set(items, index, item) ?? items\n",
        "RocList.replace_at",
    ),
    "put_at": (
        "put_at : List(a), U64, a -> List(a)\nput_at = |list, idx, item| List.map_with_index(list, |x, i| if i == idx { item } else { x })\n",
        "RocList.replace_at",
    ),
    "put_at_2": (
        "put_at : List(a), U64, a -> List(a)\nput_at = |list, idx, value| List.map_with_index(list, |x, i| if i == idx { value } else { x })\n",
        "RocList.replace_at",
    ),
    "pct_encode": (
        "pct_encode : Str -> Str\npct_encode = |text| {\n    bytes = List.fold(Str.to_utf8(text), [], |out, b| {\n        if b == 37 or b == 9 or b == 10 or b == 13 or b < 32 {\n            List.concat(out, [37, hex_upper(b / 16), hex_upper(b % 16)])\n        } else {\n            List.append(out, b)\n        }\n    })\n    Str.from_utf8_lossy(bytes)\n}\n",
        "RocText.escape_line",
    ),
    "pct_decode": (
        "pct_decode : Str -> Try(Str, [BadEncoding])\npct_decode = |text| {\n    bytes = Str.to_utf8(text)\n    decode_pct_loop(bytes, 0, List.len(bytes), [])\n}\n",
        "RocText.unescape_line",
    ),
    "decode_pct_loop": (
        "decode_pct_loop : List(U8), U64, U64, List(U8) -> Try(Str, [BadEncoding])\ndecode_pct_loop = |bytes, pos, len, out| {\n    if pos >= len {\n        match Str.from_utf8(out) {\n            Ok(s) => Ok(s)\n            Err(_) => Err(BadEncoding)\n        }\n    } else {\n        b = List.get(bytes, pos) ?? 0\n        if b == 37 {\n            if pos + 2 >= len {\n                Err(BadEncoding)\n            } else {\n                hi_b = List.get(bytes, pos + 1) ?? 0\n                lo_b = List.get(bytes, pos + 2) ?? 0\n                match (hex_val(hi_b), hex_val(lo_b)) {\n                    (Ok(hi), Ok(lo)) => decode_pct_loop(bytes, pos + 3, len, List.append(out, hi * 16 + lo))\n                    _ => Err(BadEncoding)\n                }\n            }\n        } else {\n            decode_pct_loop(bytes, pos + 1, len, List.append(out, b))\n        }\n    }\n}\n",
        "RocText.unescape_line",
    ),
    "parse_u64_or": (
        "parse_u64_or : Str, U64 -> U64\nparse_u64_or = |text, fallback| {\n    bytes = Str.to_utf8(text)\n    len = List.len(bytes)\n    if len == 0 or len > 12 {\n        fallback\n    } else {\n        parsed = digits(bytes, 0, len)\n        if parsed.ok { parsed.value } else { fallback }\n    }\n}\n",
        "RocText.digits_u64_or(text, 12, fallback)",
    ),
    "parse_u64_or_loop": (
        "parse_u64_or : Str, U64 -> U64\nparse_u64_or = |s, fallback| {\n    bytes = Str.to_utf8(s)\n    len = List.len(bytes)\n    if len == 0 {\n        fallback\n    } else {\n        parse_u64_loop(bytes, 0, len, 0, fallback)\n    }\n}\n",
        "RocText.digits_u64_or(text, 19, fallback)",
    ),
    "parse_u64_or_loop_inline": (
        "parse_u64_or : Str, U64 -> U64\nparse_u64_or = |s, fallback| {\n    bytes = Str.to_utf8(s)\n    len = List.len(bytes)\n    if len == 0 { fallback } else { parse_u64_loop(bytes, 0, len, 0, fallback) }\n}\n",
        "RocText.digits_u64_or(text, 19, fallback)",
    ),
    "parse_canonical_u64": (
        "parse_canonical_u64 : Str -> Try(U64, [Invalid])\nparse_canonical_u64 = |raw| {\n    bytes = Str.to_utf8(raw)\n    if List.len(bytes) == 0 or !List.all(bytes, |b| b >= 48 and b <= 57) {\n        Err(Invalid)\n    } else {\n        match U64.from_str(raw) {\n            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }\n            Err(_) => Err(Invalid)\n        }\n    }\n}\n",
        "RocText.canonical_u64",
    ),
    "json_quote": (
        'json_quote : Str -> Str\njson_quote = |text| {\n    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {\n        if b == 34 { List.concat(out, [92, 34]) }\n        else if b == 92 { List.concat(out, [92, 92]) }\n        else if b == 10 { List.concat(out, [92, 110]) }\n        else if b == 13 { List.concat(out, [92, 114]) }\n        else if b == 9 { List.concat(out, [92, 116]) }\n        else if b < 32 {\n            hi = b / 16\n            lo = b % 16\n            List.concat(out, [92, 117, 48, 48, if hi < 10 { 48 + hi } else { 87 + hi }, if lo < 10 { 48 + lo } else { 87 + lo }])\n        } else {\n            List.append(out, b)\n        }\n    })\n    match Str.from_utf8(List.append(escaped, 34)) {\n        Ok(s) => s\n        Err(_) => "\\"\\""\n    }\n}\n',
        "JsonText.quote",
    ),
    "seq_into": (
        "seq_into : List(U64), U64 -> List(U64)\nseq_into = |acc, n| {\n    i = List.len(acc)\n    if i >= n { acc } else { seq_into(List.append(acc, i), n) }\n}\n",
        "RocList.indices",
    ),
    "trim_ascii_bytes": (
        'trim_ascii : Str -> Str\ntrim_ascii = |text| {\n    bytes = Str.to_utf8(text)\n    trimmed = trim_end(trim_start(bytes))\n    bytes_to_str(trimmed, "")\n}\n',
        "RocText.trim",
    ),
    "as_text": (
        'as_text : List(U8) -> Str\nas_text = |bytes| match Str.from_utf8(bytes) {\n    Ok(s) => s\n    Err(_) => ""\n}\n',
        "RocText.text_of",
    ),
    "bytes_to_str": (
        'bytes_to_str : List(U8) -> Str\nbytes_to_str = |bytes| match Str.from_utf8(bytes) {\n    Ok(s) => s\n    Err(_) => ""\n}\n',
        "RocText.text_of",
    ),
    "lower": (
        'lower : Str -> Str\nlower = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {\n    Ok(t) => t\n    Err(_) => ""\n}\n',
        "RocText.lowercase",
    ),
    "trim_ascii": (
        'trim_ascii : Str -> Str\ntrim_ascii = |text| {\n    bytes = Str.to_utf8(text)\n    trimmed = trim_end(trim_start(bytes))\n    match Str.from_utf8(trimmed) {\n        Ok(s) => s\n        Err(_) => ""\n    }\n}\n',
        "RocText.trim",
    ),
    "indices": (
        "indices : U64 -> List(U64)\nindices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)\n",
        "RocList.indices",
    ),
    "range": (
        "range : U64, U64 -> List(U64)\nrange = |a, b| if b <= a { [] } else { List.map_with_index(List.repeat(0, b - a), |_z, i| a + i) }\n",
        "RocList.range",
    ),
    "encode_json_safe": (
        'encode_json_safe : RocJson -> Str\nencode_json_safe = |val| match RocJson.encode(val) {\n    Ok(s) => s\n    Err(_) => "{}"\n}\n',
        'RocJson.encode_or(value, "{}")',
    ),
    "json_bool_or": (
        "json_bool_or : RocJson, Str, Bool -> Bool\njson_bool_or = |obj, key, fallback| match RocJson.get(obj, key) {\n    Ok(v) => match RocJson.as_bool(v) {\n        Ok(b) => b\n        Err(_) => fallback\n    }\n    Err(_) => fallback\n}\n",
        "RocJson.get_bool_or",
    ),
    "json_str_or": (
        "json_str_or : RocJson, Str, Str -> Str\njson_str_or = |obj, key, fallback| match RocJson.get(obj, key) {\n    Ok(v) => match RocJson.as_string(v) {\n        Ok(s) => s\n        Err(_) => fallback\n    }\n    Err(_) => fallback\n}\n",
        "RocJson.get_string_or",
    ),
    "json_array": (
        "json_array : RocJson, Str -> List(RocJson)\njson_array = |obj, key| match RocJson.get(obj, key) {\n    Ok(v) => match RocJson.as_array(v) {\n        Ok(items) => items\n        Err(_) => []\n    }\n    Err(_) => []\n}\n",
        "RocJson.get_array_or(value, key, [])",
    ),
    "xorshift": (
        "xorshift : U64 -> U64\nxorshift = |state| {\n    s = if state == 0 { 88172645463325252 } else { state }\n    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))\n    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))\n    U64.bitwise_xor(b, U64.shl_wrap(b, 17))\n}\n",
        "Rng.step",
    ),
    "sample": (
        "sample : U64, U64 -> Draw\nsample = |rng, span| {\n    next_rng = (rng * 48271) % 2147483647\n    raw = next_rng - 1\n    if raw >= 2147483646 - (2147483646 % span) {\n        sample(next_rng, span)\n    } else { { rng: next_rng, index: raw % span } }\n}\n",
        "Rng.park_miller_draw",
    ),
    "str_field": (
        'str_field : RocJson, Str -> Str\nstr_field = |val, key| match RocJson.as_string(RocJson.get_or_null(val, key)) {\n    Ok(s) => s\n    Err(_) => ""\n}\n',
        "RocJson.get_string_or",
    ),
    "json_u64_or": (
        "json_u64_or : RocJson, Str, U64 -> U64\njson_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {\n    Ok(v) => match RocJson.as_number(v) {\n        Ok(s) => RocText.digits_u64_or(s, 19, fallback)\n        Err(_) => fallback\n    }\n    Err(_) => fallback\n}\n",
        "RocJson.get_digits_u64_or",
    ),
    "format_slot": (
        'format_slot : Str, Workspace.Slot -> Str\nformat_slot = |label, slot| match slot {\n    Empty => "Slot ${label}: (empty)"\n    Pinned(e) => "Slot ${label}: #${U64.to_str(e.seq)} ${e.input} -> ${e.summary}"\n}\n',
        "Workspace.format_slot",
    ),
    "pair": (
        'pair : U64 -> Str\npair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }\n',
        "RocText.zero_pad",
    ),
    "pad2": (
        'pad2 : U64 -> Str\npad2 = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }\n',
        "RocText.zero_pad",
    ),
    "two": (
        'two : U64 -> Str\ntwo = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }\n',
        "RocText.zero_pad",
    ),
    "level": (
        'level : Model -> Str\nlevel = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }\n',
        "Record.level_name",
    ),
    "capped": (
        'capped : Model -> Model\ncapped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost" } } else { m }\n',
        "Tape.capped",
    ),
    "handle_pin": (
        'handle_pin : Model, List(Str) -> Model\nhandle_pin = |model, words| {\n    slot = arg(words, 1)\n    if List.len(words) != 2 or (slot != "a" and slot != "b") {\n        { ..model, ok: Bool.False, extra_lines: [], message: "Use pin a or pin b." }\n    } else {\n        current = snapshot(model)\n        if current == "" {\n            { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before pinning a slot." }\n        } else {\n            entry = active_entry(model, current, summary_text(model))\n            if slot == "a" {\n                workspace = Workspace.pin_slot_a(model.workspace, entry)\n                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot A." }\n            } else {\n                workspace = Workspace.pin_slot_b(model.workspace, entry)\n                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot B." }\n            }\n        }\n    }\n}\n',
        "WorkspaceCommands.pin",
    ),
    "handle_compare": (
        'handle_compare : Model, List(Str) -> Model\nhandle_compare = |model, words| {\n    if List.len(words) != 1 {\n        { ..model, ok: Bool.False, extra_lines: [], message: "Use compare with no arguments." }\n    } else {\n        ws = model.workspace\n        row_a = format_slot("A", ws.slot_a)\n        row_b = format_slot("B", ws.slot_b)\n        if Workspace.has_comparison(ws) {\n            diff_line = match (ws.slot_a, ws.slot_b) {\n                (Pinned(a), Pinned(b)) => if a.input == b.input { "Comparison: Same input" } else { "Comparison: Different inputs" }\n                _ => "Comparison: Incomplete"\n            }\n            { ..model, ok: Bool.True, extra_lines: [row_a, row_b, diff_line], message: "Comparing pinned slots A and B." }\n        } else {\n            { ..model, ok: Bool.True, extra_lines: [row_a, row_b], message: "Pin both slots with pin a and pin b to compare." }\n        }\n    }\n}\n',
        "WorkspaceCommands.compare",
    ),
    "active_entry": (
        "active_entry : Model, Str, Str -> Workspace.Entry\nactive_entry = |model, current, summary| {\n    recent = Workspace.recent_entries(model.workspace)\n    match List.get(recent, 0) {\n        Ok(latest) if latest.input == current => latest\n        _ => { seq: 0, label: current, input: current, summary }\n    }\n}\n",
        "Workspace.current_entry",
    ),
    "sample_draw": (
        "sample : U64, U64 -> Draw\nsample = |rng, span| {\n    drawn = Rng.park_miller_draw(rng, span) ?? { state: rng, index: 0 }\n    { rng: drawn.state, index: drawn.index }\n}\n",
        "Rng.park_miller_sample",
    ),
    "tape_play_fold": (
        "play : Model, Str -> Model\nplay = |m, keys| List.fold(Str.to_utf8(keys), m, |acc, b| update(acc, 1, RocText.text_of([b])))\n",
        "Tape.play",
    ),
    "tape_play_fold_2": (
        "play : Model, Str -> Model\nplay = |m, keys| List.fold(Str.to_utf8(keys), m, |state, key| update(state, 1, RocText.text_of([key])))\n",
        "Tape.play",
    ),
    "tape_play_fold_3": (
        "play : Model, Str -> Model\nplay = |start, tape|\n    List.fold(Str.to_utf8(tape), start, |m, c| update(m, 1, RocText.text_of([c])))\n",
        "Tape.play",
    ),
    "tape_play_fold_4": (
        "play : Model, Str -> Model\nplay = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| update(state, 1, RocText.text_of([b])))\n",
        "Tape.play",
    ),
    # Text kept beside a save by hand (#32066), now HistorySave's (#32030).
    "save_extra_model": (
        "= |model| RocJson.with_field(snapshot_body(model), ",
        "HistorySave.with_note or HistorySave.with_list",
    ),
    "save_extra_m": (
        "= |m| RocJson.with_field(snapshot_body(m), ",
        "HistorySave.with_note or HistorySave.with_list",
    ),
}

# File, helper: why the copy stays.
ALLOWED: dict[tuple[str, str], str] = {}

# Primitives that id-foundation provides to sibling packages (#32030). A
# package whose manifest already depends on id-foundation must import them
# instead of keeping a private copy; packages without that dependency are
# not scanned, so a strictly zero-dependency package may still carry one.
PACKAGE_CANON = {
    "byte_at": (
        "byte_at : List(U8), U64 -> U8\nbyte_at = |bytes, idx| List.get(bytes, idx) ?? 0\n",
        "Ascii.byte_at",
    ),
    "is_ws": (
        "is_ws : U8 -> Bool\nis_ws = |b| b == 32 or b == 9 or b == 10 or b == 13\n",
        "Ascii.is_whitespace",
    ),
    "hex_nibble": (
        "hex_nibble : U8 -> U8\nhex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }\n",
        "JsonString.hex_digit",
    ),
    "max_u64": ("max_u64 : U64\nmax_u64 = 18446744073709551615\n", "Sat.u64_max"),
    "sat_add": (
        "sat_add : U64, U64 -> U64\nsat_add = |a, b| if max_u64 - a < b { max_u64 } else { a + b }\n",
        "Sat.add",
    ),
    "sat_sub": (
        "sat_sub : U64, U64 -> U64\nsat_sub = |a, b| if a < b { 0 } else { a - b }\n",
        "Sat.sub",
    ),
    "min_u64": (
        "min_u64 : U64, U64 -> U64\nmin_u64 = |a, b| if a < b { a } else { b }\n",
        "Sat.min",
    ),
}
FOUNDATION_DEPENDENCY = '"../id-foundation/package.roc"'


def foundation_packages(root):
    """Package folders whose manifest depends on id-foundation."""
    found = []
    for manifest in sorted((root / "packages").glob("*/package.roc")):
        if manifest.parent.name == "id-foundation":
            continue
        if FOUNDATION_DEPENDENCY in manifest.read_text(
            encoding="utf-8", errors="replace"
        ):
            found.append(manifest.parent)
    return found


def package_violations(root):
    found = []
    root = root.resolve()
    for folder in foundation_packages(root):
        for path in sorted(folder.glob("*.roc")):
            text = path.read_text(encoding="utf-8", errors="replace")
            rel = str(path.relative_to(root))
            for name, (body, shared) in PACKAGE_CANON.items():
                if body in text and (rel, name) not in ALLOWED:
                    found.append((rel, name, shared))
    return found


def scanned(root, files):
    """Every app .roc file, or only those of ``files`` under ``root/apps``."""
    apps = (root / "apps").resolve()
    if files is None:
        return sorted(apps.glob("**/*.roc"))
    picked = set()
    for name in files:
        path = Path(name)
        for candidate in (path, root / path, root.parent.parent / path):
            full = candidate.resolve()
            if full.is_file() and full.suffix == ".roc" and apps in full.parents:
                picked.add(full)
                break
    return sorted(picked)


def violations(root, files=None):
    found = []
    root = root.resolve()
    for path in scanned(root, files):
        text = path.read_text(encoding="utf-8", errors="replace")
        rel = str(path.relative_to(root))
        for name, (body, shared) in CANON.items():
            if body in text and (rel, name) not in ALLOWED:
                found.append((rel, name, shared))
    return found


def main(argv):
    parser = argparse.ArgumentParser(
        description=__doc__.splitlines()[0], allow_abbrev=False
    )
    parser.add_argument(
        "--root", type=Path, default=ROOT, help="the pkgs/id directory to scan"
    )
    parser.add_argument(
        "files",
        nargs="*",
        help="check only these .roc files under apps/, given from the repository "
        "root or from pkgs/id (other paths are ignored); default: every app file",
    )
    args = parser.parse_args(argv)
    found = violations(args.root, args.files if args.files else None)
    if not args.files:
        found += package_violations(args.root)
    for rel, name, shared in found:
        print(f"{rel}: copies `{name}`; call {shared} instead")
    if found:
        print(f"{len(found)} copied helper(s) found", file=sys.stderr)
        return 1
    scope = f" in {len(args.files)} named file(s)" if args.files else ""
    print(
        f"no copies of the {len(CANON) + len(PACKAGE_CANON)} shared helpers found{scope}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
