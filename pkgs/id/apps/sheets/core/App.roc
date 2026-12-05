import lib.Line
import lib.RocJson
import lib.Ui

## Reactive Excel-but-Python spreadsheet engine in pure Roc.
##
## Features:
## - Cell grid (`A1`..`Z99`) with formula dependency graph and Kahn topological DAG
##   evaluation in deterministic sorted order.
## - Fixed-point scaled integer arithmetic (`1_000_000` scale = 6 decimal places)
##   for 100% deterministic wasm32 & x64musl evaluation.
## - Python-expression formulas: numbers, strings, cell refs (`A1`), ranges (`A1:A5`),
##   arithmetic (`+`, `-`, `*`, `/`, `%`, unary `-`, parentheses), and functions
##   (`SUM`, `AVG`, `MIN`, `MAX`, `COUNT`, `ROUND`, `ABS`, `LEN`, `UPPER`, `LOWER`).
## - Direct and indirect cycle detection (`#CYCLE!`), isolated cell error handling
##   (`#ERR: ZeroDivisionError`, `#ERR: SyntaxError`), and ambient Python sandbox
##   refusal (`#ERR: sandbox_forbidden`).
## - Semantic UI JSON v1 (`Ui.render_json`), `RocJson.encode` records, total
##   `snapshot`/`restore`, and escape-free `roc-stdio` line protocol.

CellVal : [Num(I64), Text(Str), Cycle, ErrVal(Str), Empty]

CellEntry : {
    id : Str,
    expr : Str,
    val : CellVal,
    deps : List(Str),
}

Model : {
    cells : List(CellEntry),
    eval_order : List(Str),
    steps : U64,
    last_reply : Str,
    stdio_lines : List(Str),
}

Token : [
    TNum(I64),
    TStr(Str),
    TIdent(Str),
    TPlus,
    TMinus,
    TStar,
    TSlash,
    TPercent,
    TLParen,
    TRParen,
    TComma,
    TColon,
    TInvalid,
]

ArgVal : [ASingle(CellVal), ARange(List(CellVal))]

ParseOutcome : Try({ val : CellVal, next : U64 }, [ParseErr(Str)])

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

fp_scale : I64
fp_scale = 1_000_000

init : U64 -> Model
init = |_seed| {
    seeded = [
        { id: "A1", expr: "10" },
        { id: "A2", expr: "20" },
        { id: "A3", expr: "30" },
        { id: "B1", expr: "=sum(A1:A3)" },
        { id: "B2", expr: "=round(B1 * 1.5, 2)" },
    ]
    evaled = evaluate_sheet(seeded)
    reply = "READY sheets cells=5 B1=${val_to_str(lookup_val(evaled.cells, "B1"))} B2=${val_to_str(lookup_val(evaled.cells, "B2"))}"
    {
        cells: evaled.cells,
        eval_order: evaled.order,
        steps: 0,
        last_reply: reply,
        stdio_lines: [reply],
    }
}

wants : Model -> Str
wants = |_model| "{}"

# --- Command Dispatch (WASM + stdio) ---------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    clean = Line.format_line(raw_ev)
    if clean == "" {
        model
    } else if Str.starts_with(clean, "{") {
        match RocJson.decode(clean) {
            Ok(doc) => apply_json_event(model, doc)
            Err(_) => apply_line_cmd(model, clean)
        }
    } else {
        apply_line_cmd(model, clean)
    }
}

apply_json_event : Model, RocJson -> Model
apply_json_event = |model, doc| {
    cmd = upper_ascii(json_str_or(doc, "cmd", ""))
    if cmd == "SET" {
        cell = json_str_or(doc, "cell", "")
        expr = json_str_or(doc, "expr", "")
        apply_set(model, cell, expr)
    } else if cmd == "UNSET" {
        apply_unset(model, json_str_or(doc, "cell", ""))
    } else if cmd == "GET" {
        apply_get(model, json_str_or(doc, "cell", ""))
    } else if cmd == "CLEAR" {
        apply_clear(model)
    } else if cmd == "EVAL" {
        apply_eval(model)
    } else if cmd == "LIST" {
        apply_list(model)
    } else {
        match RocJson.get(doc, "cells") {
            Ok(cells_val) => match RocJson.as_object(cells_val) {
                Ok(fields) => {
                    raw_pairs = List.fold(fields, [], |acc, f| {
                        norm_id = normalize_cell_id(f.key)
                        if norm_id == "" {
                            acc
                        } else {
                            expr_s = match f.value {
                                String(s) => s
                                Number(n) => n
                                _ => ""
                            }
                            upsert_raw_pair(acc, norm_id, expr_s)
                        }
                    })
                    evaled = evaluate_sheet(raw_pairs)
                    reply = "EVAL_OK count=${U64.to_str(List.len(evaled.cells))}"
                    {
                        cells: evaled.cells,
                        eval_order: evaled.order,
                        steps: model.steps + 1,
                        last_reply: reply,
                        stdio_lines: [reply],
                    }
                }
                Err(_) => model
            }
            Err(_) => model
        }
    }
}

apply_line_cmd : Model, Str -> Model
apply_line_cmd = |model, line| {
    split0 = split_first_word(line)
    verb = upper_ascii(split0.first)
    match verb {
        "" => model
        "SET" => {
            split1 = split_first_word(split0.rest)
            apply_set(model, split1.first, split1.rest)
        }
        "UNSET" => {
            split1 = split_first_word(split0.rest)
            apply_unset(model, split1.first)
        }
        "GET" => {
            split1 = split_first_word(split0.rest)
            apply_get(model, split1.first)
        }
        "CLEAR" => apply_clear(model)
        "LIST" => apply_list(model)
        "EVAL" => apply_eval(model)
        "QUIT" => {
            {
                cells: model.cells,
                eval_order: model.eval_order,
                steps: model.steps + 1,
                last_reply: "BYE",
                stdio_lines: ["BYE"],
            }
        }
        "HELP" => {
            msg = "COMMANDS: SET <CELL> <EXPR> | UNSET <CELL> | GET <CELL> | LIST | EVAL | CLEAR | QUIT"
            {
                cells: model.cells,
                eval_order: model.eval_order,
                steps: model.steps + 1,
                last_reply: msg,
                stdio_lines: [msg],
            }
        }
        _ => {
            msg = "ERR: unknown_command"
            {
                cells: model.cells,
                eval_order: model.eval_order,
                steps: model.steps + 1,
                last_reply: msg,
                stdio_lines: [msg],
            }
        }
    }
}

apply_set : Model, Str, Str -> Model
apply_set = |model, raw_cell, expr| {
    cell_id = normalize_cell_id(raw_cell)
    if cell_id == "" {
        msg = "ERR: invalid_cell"
        {
            cells: model.cells,
            eval_order: model.eval_order,
            steps: model.steps + 1,
            last_reply: msg,
            stdio_lines: [msg],
        }
    } else {
        existing = List.map(model.cells, |c| { id: c.id, expr: c.expr })
        updated_raw = upsert_raw_pair(existing, cell_id, expr)
        evaled = evaluate_sheet(updated_raw)
        val_str = val_to_str(lookup_val(evaled.cells, cell_id))
        reply = "SET_OK ${cell_id}=${val_str}"
        {
            cells: evaled.cells,
            eval_order: evaled.order,
            steps: model.steps + 1,
            last_reply: reply,
            stdio_lines: [reply],
        }
    }
}

apply_unset : Model, Str -> Model
apply_unset = |model, raw_cell| {
    cell_id = normalize_cell_id(raw_cell)
    if cell_id == "" {
        msg = "ERR: invalid_cell"
        { ..model, steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
    } else {
        saved = List.keep_if(model.cells, |c| c.id != cell_id)
        msg = "UNSET_OK ${cell_id}"
        if List.len(saved) == List.len(model.cells) {
            { ..model, steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
        } else {
            evaled = evaluate_sheet(List.map(saved, |c| { id: c.id, expr: c.expr }))
            {
                cells: evaled.cells,
                eval_order: evaled.order,
                steps: model.steps + 1,
                last_reply: msg,
                stdio_lines: [msg],
            }
        }
    }
}

apply_get : Model, Str -> Model
apply_get = |model, raw_cell| {
    cell_id = normalize_cell_id(raw_cell)
    if cell_id == "" {
        msg = "ERR: invalid_cell"
        {
            cells: model.cells,
            eval_order: model.eval_order,
            steps: model.steps + 1,
            last_reply: msg,
            stdio_lines: [msg],
        }
    } else {
        val_str = val_to_str(lookup_val(model.cells, cell_id))
        reply = "VAL ${cell_id}=${val_str}"
        {
            cells: model.cells,
            eval_order: model.eval_order,
            steps: model.steps + 1,
            last_reply: reply,
            stdio_lines: [reply],
        }
    }
}

apply_clear : Model -> Model
apply_clear = |model| {
    {
        cells: [],
        eval_order: [],
        steps: model.steps + 1,
        last_reply: "CLEARED",
        stdio_lines: ["CLEARED"],
    }
}

apply_list : Model -> Model
apply_list = |model| {
    if List.is_empty(model.cells) {
        {
            cells: model.cells,
            eval_order: model.eval_order,
            steps: model.steps + 1,
            last_reply: "EMPTY",
            stdio_lines: ["EMPTY"],
        }
    } else {
        lines = List.map(model.cells, |c| "${c.id}=${val_to_str(c.val)} (${c.expr})")
        summary = Str.join_with(List.map(model.cells, |c| "${c.id}=${val_to_str(c.val)}"), " ")
        {
            cells: model.cells,
            eval_order: model.eval_order,
            steps: model.steps + 1,
            last_reply: "LIST ${summary}",
            stdio_lines: lines,
        }
    }
}

apply_eval : Model -> Model
apply_eval = |model| {
    raw_pairs = List.map(model.cells, |c| { id: c.id, expr: c.expr })
    evaled = evaluate_sheet(raw_pairs)
    order_s = Str.join_with(evaled.order, ",")
    reply = "EVAL_OK count=${U64.to_str(List.len(evaled.cells))} order=${order_s}"
    {
        cells: evaled.cells,
        eval_order: evaled.order,
        steps: model.steps + 1,
        last_reply: reply,
        stdio_lines: [reply],
    }
}

# --- DAG Dependency Graph & Topological Evaluation -------------------------

RawCell : { id : Str, expr : Str }

PreparedCell : {
    id : Str,
    expr : Str,
    is_formula : Bool,
    sandbox_blocked : Bool,
    tokens : List(Token),
    deps : List(Str),
}

evaluate_sheet : List(RawCell) -> { cells : List(CellEntry), order : List(Str) }
evaluate_sheet = |raw_cells| {
    sorted_raw = sort_raw_cells(raw_cells)
    defined_ids = List.map(sorted_raw, |c| c.id)
    prepared = List.map(sorted_raw, |rc| prepare_cell(rc, defined_ids))
    kahn = topo_sort_kahn(prepared, [], [])
    evaluated_map = eval_in_order(kahn.order, prepared, [])
    final_cells = List.map(prepared, |pc| {
        v = if List.any(kahn.cyclic, |cid| cid == pc.id) {
            Cycle
        } else {
            lookup_eval(evaluated_map, pc.id)
        }
        {
            id: pc.id,
            expr: pc.expr,
            val: v,
            deps: pc.deps,
        }
    })
    { cells: final_cells, order: kahn.order }
}

prepare_cell : RawCell, List(Str) -> PreparedCell
prepare_cell = |rc, defined_ids| {
    trimmed = trim_spaces_str(rc.expr)
    if Str.starts_with(trimmed, "=") {
        body = trim_spaces_str(drop_prefix_bytes(trimmed, 1))
        if is_sandbox_forbidden(body) {
            {
                id: rc.id,
                expr: rc.expr,
                is_formula: Bool.True,
                sandbox_blocked: Bool.True,
                tokens: [],
                deps: [],
            }
        } else {
            toks = tokenize_formula(body)
            all_deps = extract_deps_from_tokens(toks, 0, List.len(toks), [])
            defined_deps = List.keep_if(all_deps, |d| List.any(defined_ids, |x| x == d))
            {
                id: rc.id,
                expr: rc.expr,
                is_formula: Bool.True,
                sandbox_blocked: Bool.False,
                tokens: toks,
                deps: defined_deps,
            }
        }
    } else {
        {
            id: rc.id,
            expr: rc.expr,
            is_formula: Bool.False,
            sandbox_blocked: Bool.False,
            tokens: [],
            deps: [],
        }
    }
}

topo_sort_kahn : List(PreparedCell), List(Str), List(Str) -> { order : List(Str), cyclic : List(Str) }
topo_sort_kahn = |cells, done, _unused| {
    ready = List.fold(cells, [], |acc, c| {
        if List.any(done, |d| d == c.id) {
            acc
        } else {
            all_met = List.all(c.deps, |dep| List.any(done, |d| d == dep))
            if all_met { List.append(acc, c.id) } else { acc }
        }
    })
    if List.is_empty(ready) {
        remaining = List.fold(cells, [], |acc, c| {
            if List.any(done, |d| d == c.id) { acc } else { List.append(acc, c.id) }
        })
        { order: done, cyclic: remaining }
    } else {
        topo_sort_kahn(cells, List.concat(done, ready), [])
    }
}

EvalPair : { id : Str, val : CellVal }

eval_in_order : List(Str), List(PreparedCell), List(EvalPair) -> List(EvalPair)
eval_in_order = |order, prepared, acc| {
    List.fold(order, acc, |env, cid| {
        v = match find_prepared(prepared, cid) {
            Ok(pc) => eval_prepared_cell(pc, env)
            Err(_) => Empty
        }
        List.append(env, { id: cid, val: v })
    })
}

find_prepared : List(PreparedCell), Str -> Try(PreparedCell, [NotFound])
find_prepared = |cells, cid| match List.find_first(cells, |c| c.id == cid) {
    Ok(c) => Ok(c)
    Err(_) => Err(NotFound)
}

lookup_eval : List(EvalPair), Str -> CellVal
lookup_eval = |env, cid| match List.find_first(env, |p| p.id == cid) {
    Ok(p) => p.val
    Err(_) => Empty
}

eval_prepared_cell : PreparedCell, List(EvalPair) -> CellVal
eval_prepared_cell = |pc, env| {
    if !pc.is_formula {
        eval_literal(pc.expr)
    } else if pc.sandbox_blocked {
        ErrVal("sandbox_forbidden")
    } else if List.is_empty(pc.tokens) {
        ErrVal("SyntaxError")
    } else if List.any(pc.tokens, is_invalid_token) {
        ErrVal("SyntaxError")
    } else {
        match parse_expr(pc.tokens, 0, env, 0) {
            Ok(res) =>
                if res.next == List.len(pc.tokens) {
                    res.val
                } else {
                    ErrVal("SyntaxError")
                }
            Err(ParseErr(msg)) =>
                if msg == "#CYCLE!" {
                    Cycle
                } else {
                    ErrVal(msg)
                }
        }
    }
}

is_invalid_token : Token -> Bool
is_invalid_token = |t| match t {
    TInvalid => Bool.True
    _ => Bool.False
}

eval_literal : Str -> CellVal
eval_literal = |raw| {
    t = trim_spaces_str(raw)
    if t == "" {
        Empty
    } else {
        bytes = Str.to_utf8(t)
        len = List.len(bytes)
        if len >= 2 and byte_at(bytes, 0) == 34 and byte_at(bytes, len - 1) == 34 {
            Text(bytes_to_str(List.sublist(bytes, { start: 1, len: len - 2 })))
        } else {
            match parse_fp_bytes(bytes, 0, len) {
                Ok(n) => Num(n)
                Err(_) => Text(bytes_to_str(bytes))
            }
        }
    }
}

# --- Ambient Python Sandbox Detection --------------------------------------

is_sandbox_forbidden : Str -> Bool
is_sandbox_forbidden = |expr| {
    bytes = Str.to_utf8(expr)
    clean = bytes_to_str(bytes)
    low = bytes_to_str(lowercase_bytes(bytes))
    Str.contains(clean, "__import__")
        or Str.contains(clean, "__builtins__")
        or Str.contains(clean, "__subclasses__")
        or Str.contains(clean, "__globals__")
        or Str.contains(low, "import ")
        or Str.contains(low, "import\t")
        or low == "import"
        or Str.contains(low, "os.")
        or Str.contains(low, "sys.")
        or Str.contains(low, "open(")
        or Str.contains(low, "subprocess")
        or Str.contains(low, "socket")
        or Str.contains(low, "eval(")
        or Str.contains(low, "exec(")
        or Str.contains(low, "compile(")
        or Str.contains(low, "getattr(")
}

# --- Formula Tokenizer -----------------------------------------------------

tokenize_formula : Str -> List(Token)
tokenize_formula = |body| {
    bytes = Str.to_utf8(body)
    tokenize_loop(bytes, 0, List.len(bytes), [])
}

tokenize_loop : List(U8), U64, U64, List(Token) -> List(Token)
tokenize_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            tokenize_loop(bytes, idx + 1, len, acc)
        } else if b == 43 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TPlus))
        } else if b == 45 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TMinus))
        } else if b == 42 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TStar))
        } else if b == 47 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TSlash))
        } else if b == 37 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TPercent))
        } else if b == 40 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TLParen))
        } else if b == 41 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TRParen))
        } else if b == 44 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TComma))
        } else if b == 58 {
            tokenize_loop(bytes, idx + 1, len, List.append(acc, TColon))
        } else if b == 34 or b == 39 {
            scanned = scan_string_lit(bytes, idx + 1, len, b, [])
            if scanned.ok {
                tokenize_loop(bytes, scanned.next, len, List.append(acc, TStr(scanned.text)))
            } else {
                List.append(acc, TInvalid)
            }
        } else if is_digit(b) {
            scanned = scan_number_lit(bytes, idx, len)
            match parse_fp_bytes(bytes, idx, scanned) {
                Ok(n) => tokenize_loop(bytes, scanned, len, List.append(acc, TNum(n)))
                Err(_) => List.append(acc, TInvalid)
            }
        } else if is_ident_start(b) {
            end_i = scan_ident(bytes, idx, len)
            ident = bytes_to_str(List.sublist(bytes, { start: idx, len: end_i - idx }))
            tokenize_loop(bytes, end_i, len, List.append(acc, TIdent(ident)))
        } else {
            List.append(acc, TInvalid)
        }
    }
}

scan_string_lit : List(U8), U64, U64, U8, List(U8) -> { ok : Bool, text : Str, next : U64 }
scan_string_lit = |bytes, idx, len, quote, acc| {
    if idx >= len {
        { ok: Bool.False, text: "", next: len }
    } else {
        b = byte_at(bytes, idx)
        if b == quote {
            { ok: Bool.True, text: bytes_to_str(acc), next: idx + 1 }
        } else if b == 92 and idx + 1 < len {
            scan_string_lit(bytes, idx + 2, len, quote, List.append(acc, byte_at(bytes, idx + 1)))
        } else {
            scan_string_lit(bytes, idx + 1, len, quote, List.append(acc, b))
        }
    }
}

scan_number_lit : List(U8), U64, U64 -> U64
scan_number_lit = |bytes, idx, len| {
    i1 = scan_digits(bytes, idx, len)
    if i1 < len and byte_at(bytes, i1) == 46 {
        scan_digits(bytes, i1 + 1, len)
    } else {
        i1
    }
}

scan_digits : List(U8), U64, U64 -> U64
scan_digits = |bytes, idx, len|
    if idx < len and is_digit(byte_at(bytes, idx)) { scan_digits(bytes, idx + 1, len) } else { idx }

scan_ident : List(U8), U64, U64 -> U64
scan_ident = |bytes, idx, len|
    if idx < len and is_ident_char(byte_at(bytes, idx)) { scan_ident(bytes, idx + 1, len) } else { idx }

# --- Dependency Extraction -------------------------------------------------

extract_deps_from_tokens : List(Token), U64, U64, List(Str) -> List(Str)
extract_deps_from_tokens = |toks, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        match token_at(toks, idx) {
            TIdent(name) => {
                if idx + 2 < len {
                    match token_at(toks, idx + 1) {
                        TColon => match token_at(toks, idx + 2) {
                            TIdent(end_name) => {
                                refs = expand_range_ids(name, end_name)
                                next_acc = add_unique_strs(acc, refs)
                                extract_deps_from_tokens(toks, idx + 3, len, next_acc)
                            }
                            _ => extract_deps_from_tokens(toks, idx + 1, len, acc)
                        }
                        TLParen => extract_deps_from_tokens(toks, idx + 1, len, acc)
                        _ => {
                            cid = normalize_cell_id(name)
                            next_acc = if cid != "" { add_unique_str(acc, cid) } else { acc }
                            extract_deps_from_tokens(toks, idx + 1, len, next_acc)
                        }
                    }
                } else {
                    is_call = if idx + 1 < len {
                        match token_at(toks, idx + 1) {
                            TLParen => Bool.True
                            _ => Bool.False
                        }
                    } else {
                        Bool.False
                    }
                    next_acc = if is_call {
                        acc
                    } else {
                        cid = normalize_cell_id(name)
                        if cid != "" { add_unique_str(acc, cid) } else { acc }
                    }
                    extract_deps_from_tokens(toks, idx + 1, len, next_acc)
                }
            }
            _ => extract_deps_from_tokens(toks, idx + 1, len, acc)
        }
    }
}

# --- Recursive Descent Formula Evaluator -----------------------------------

parse_expr : List(Token), U64, List(EvalPair), U64 -> ParseOutcome
parse_expr = |toks, idx, env, depth| {
    if depth > 48 {
        Err(ParseErr("SyntaxError"))
    } else {
        parse_add_sub(toks, idx, env, depth + 1)
    }
}

parse_add_sub : List(Token), U64, List(EvalPair), U64 -> ParseOutcome
parse_add_sub = |toks, idx, env, depth| {
    match parse_mul_div(toks, idx, env, depth) {
        Err(e) => Err(e)
        Ok(lhs) => parse_add_sub_tail(toks, lhs.next, lhs.val, env, depth)
    }
}

parse_add_sub_tail : List(Token), U64, CellVal, List(EvalPair), U64 -> ParseOutcome
parse_add_sub_tail = |toks, idx, acc, env, depth| {
    if idx >= List.len(toks) {
        Ok({ val: acc, next: idx })
    } else {
        match token_at(toks, idx) {
            TPlus => match parse_mul_div(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 0) {
                    Ok(v) => parse_add_sub_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            TMinus => match parse_mul_div(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 1) {
                    Ok(v) => parse_add_sub_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            _ => Ok({ val: acc, next: idx })
        }
    }
}

parse_mul_div : List(Token), U64, List(EvalPair), U64 -> ParseOutcome
parse_mul_div = |toks, idx, env, depth| {
    match parse_unary(toks, idx, env, depth) {
        Err(e) => Err(e)
        Ok(lhs) => parse_mul_div_tail(toks, lhs.next, lhs.val, env, depth)
    }
}

parse_mul_div_tail : List(Token), U64, CellVal, List(EvalPair), U64 -> ParseOutcome
parse_mul_div_tail = |toks, idx, acc, env, depth| {
    if idx >= List.len(toks) {
        Ok({ val: acc, next: idx })
    } else {
        match token_at(toks, idx) {
            TStar => match parse_unary(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 2) {
                    Ok(v) => parse_mul_div_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            TSlash => match parse_unary(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 3) {
                    Ok(v) => parse_mul_div_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            TPercent => match parse_unary(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 4) {
                    Ok(v) => parse_mul_div_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            _ => Ok({ val: acc, next: idx })
        }
    }
}

parse_unary : List(Token), U64, List(EvalPair), U64 -> ParseOutcome
parse_unary = |toks, idx, env, depth| {
    if idx >= List.len(toks) {
        Err(ParseErr("SyntaxError"))
    } else {
        match token_at(toks, idx) {
            TMinus => match parse_unary(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(inner) => match inner.val {
                    Num(n) => Ok({ val: Num(0 - n), next: inner.next })
                    ErrVal(m) => Err(ParseErr(m))
                    Cycle => Err(ParseErr("#CYCLE!"))
                    _ => Err(ParseErr("TypeError"))
                }
            }
            TPlus => parse_unary(toks, idx + 1, env, depth)
            _ => parse_primary(toks, idx, env, depth)
        }
    }
}

parse_primary : List(Token), U64, List(EvalPair), U64 -> ParseOutcome
parse_primary = |toks, idx, env, depth| {
    if idx >= List.len(toks) {
        Err(ParseErr("SyntaxError"))
    } else {
        match token_at(toks, idx) {
            TNum(n) => Ok({ val: Num(n), next: idx + 1 })
            TStr(s) => Ok({ val: Text(s), next: idx + 1 })
            TLParen => match parse_expr(toks, idx + 1, env, depth + 1) {
                Err(e) => Err(e)
                Ok(inner) =>
                    if inner.next < List.len(toks) {
                        match token_at(toks, inner.next) {
                            TRParen => Ok({ val: inner.val, next: inner.next + 1 })
                            _ => Err(ParseErr("SyntaxError"))
                        }
                    } else {
                        Err(ParseErr("SyntaxError"))
                    }
            }
            TIdent(name) => {
                is_call = if idx + 1 < List.len(toks) {
                    match token_at(toks, idx + 1) {
                        TLParen => Bool.True
                        _ => Bool.False
                    }
                } else {
                    Bool.False
                }
                if is_call {
                    parse_call(name, toks, idx + 2, env, depth + 1)
                } else {
                    cid = normalize_cell_id(name)
                    if cid == "" {
                        Err(ParseErr("NameError"))
                    } else {
                        v = lookup_eval(env, cid)
                        match v {
                            Empty => Ok({ val: Num(0), next: idx + 1 })
                            Cycle => Err(ParseErr("#CYCLE!"))
                            ErrVal(m) => Err(ParseErr(m))
                            _ => Ok({ val: v, next: idx + 1 })
                        }
                    }
                }
            }
            _ => Err(ParseErr("SyntaxError"))
        }
    }
}

parse_call : Str, List(Token), U64, List(EvalPair), U64 -> ParseOutcome
parse_call = |fname, toks, idx, env, depth| {
    match parse_arg_list(toks, idx, env, depth, []) {
        Err(e) => Err(e)
        Ok(parsed) => match eval_builtin(upper_ascii(fname), parsed.args) {
            Ok(v) => Ok({ val: v, next: parsed.next })
            Err(e) => Err(e)
        }
    }
}

parse_arg_list : List(Token), U64, List(EvalPair), U64, List(ArgVal) -> Try({ args : List(ArgVal), next : U64 }, [ParseErr(Str)])
parse_arg_list = |toks, idx, env, depth, acc| {
    if idx >= List.len(toks) {
        Err(ParseErr("SyntaxError"))
    } else {
        match token_at(toks, idx) {
            TRParen => Ok({ args: acc, next: idx + 1 })
            _ => {
                match parse_one_arg(toks, idx, env, depth) {
                    Err(e) => Err(e)
                    Ok(arg_res) => {
                        next_acc = List.append(acc, arg_res.arg)
                        if arg_res.next >= List.len(toks) {
                            Err(ParseErr("SyntaxError"))
                        } else {
                            match token_at(toks, arg_res.next) {
                                TRParen => Ok({ args: next_acc, next: arg_res.next + 1 })
                                TComma => parse_arg_list(toks, arg_res.next + 1, env, depth, next_acc)
                                _ => Err(ParseErr("SyntaxError"))
                            }
                        }
                    }
                }
            }
        }
    }
}

parse_one_arg : List(Token), U64, List(EvalPair), U64 -> Try({ arg : ArgVal, next : U64 }, [ParseErr(Str)])
parse_one_arg = |toks, idx, env, depth| {
    is_range = if idx + 2 < List.len(toks) {
        match token_at(toks, idx) {
            TIdent(_) => match token_at(toks, idx + 1) {
                TColon => match token_at(toks, idx + 2) {
                    TIdent(_) => Bool.True
                    _ => Bool.False
                }
                _ => Bool.False
            }
            _ => Bool.False
        }
    } else {
        Bool.False
    }
    if is_range {
        start_id = match token_at(toks, idx) {
            TIdent(s) => s
            _ => ""
        }
        end_id = match token_at(toks, idx + 2) {
            TIdent(s) => s
            _ => ""
        }
        refs = expand_range_ids(start_id, end_id)
        if List.is_empty(refs) {
            Err(ParseErr("SyntaxError"))
        } else {
            vals = List.map(refs, |cid| lookup_eval(env, cid))
            Ok({ arg: ARange(vals), next: idx + 3 })
        }
    } else {
        match parse_expr(toks, idx, env, depth) {
            Err(e) => Err(e)
            Ok(res) => Ok({ arg: ASingle(res.val), next: res.next })
        }
    }
}

eval_builtin : Str, List(ArgVal) -> Try(CellVal, [ParseErr(Str)])
eval_builtin = |name, args| {
    match name {
        "SUM" => match flatten_nums(args) {
            Err(e) => Err(e)
            Ok(nums) => Ok(Num(List.fold(nums, 0, |a, b| a + b)))
        }
        "AVG" => match flatten_nums(args) {
            Err(e) => Err(e)
            Ok(nums) => {
                cnt = List.len(nums)
                if cnt == 0 {
                    Err(ParseErr("ZeroDivisionError"))
                } else {
                    total = List.fold(nums, 0, |a, b| a + b)
                    div_fp_val(total, cnt.to_i64_wrap() * fp_scale)
                }
            }
        }
        "MIN" => match flatten_nums(args) {
            Err(e) => Err(e)
            Ok(nums) => match List.get(nums, 0) {
                Err(_) => Ok(Num(0))
                Ok(first) => Ok(Num(List.fold(nums, first, |a, b| if b < a { b } else { a })))
            }
        }
        "MAX" => match flatten_nums(args) {
            Err(e) => Err(e)
            Ok(nums) => match List.get(nums, 0) {
                Err(_) => Ok(Num(0))
                Ok(first) => Ok(Num(List.fold(nums, first, |a, b| if b > a { b } else { a })))
            }
        }
        "COUNT" => match flatten_nums(args) {
            Err(e) => Err(e)
            Ok(nums) => Ok(Num(List.len(nums).to_i64_wrap() * fp_scale))
        }
        "ROUND" => {
            if List.len(args) == 1 {
                match arg_as_num(args, 0) {
                    Ok(x) => Ok(Num(round_fp(x, 0)))
                    Err(e) => Err(e)
                }
            } else if List.len(args) == 2 {
                match arg_as_num(args, 0) {
                    Err(e) => Err(e)
                    Ok(x) => match arg_as_num(args, 1) {
                        Err(e) => Err(e)
                        Ok(d_fp) => {
                            nd = d_fp / fp_scale
                            Ok(Num(round_fp(x, nd)))
                        }
                    }
                }
            } else {
                Err(ParseErr("TypeError"))
            }
        }
        "ABS" => {
            if List.len(args) == 1 {
                match arg_as_num(args, 0) {
                    Ok(x) => Ok(Num(if x < 0 { 0 - x } else { x }))
                    Err(e) => Err(e)
                }
            } else {
                Err(ParseErr("TypeError"))
            }
        }
        "LEN" => {
            if List.len(args) == 1 {
                match List.get(args, 0) {
                    Ok(ASingle(v)) => {
                        s = val_to_str(v)
                        Ok(Num(List.len(Str.to_utf8(s)).to_i64_wrap() * fp_scale))
                    }
                    Ok(ARange(vs)) => Ok(Num(List.len(vs).to_i64_wrap() * fp_scale))
                    Err(_) => Err(ParseErr("TypeError"))
                }
            } else {
                Err(ParseErr("TypeError"))
            }
        }
        "UPPER" => {
            if List.len(args) == 1 {
                match List.get(args, 0) {
                    Ok(ASingle(v)) => Ok(Text(upper_ascii(val_to_str(v))))
                    _ => Err(ParseErr("TypeError"))
                }
            } else {
                Err(ParseErr("TypeError"))
            }
        }
        "LOWER" => {
            if List.len(args) == 1 {
                match List.get(args, 0) {
                    Ok(ASingle(v)) => Ok(Text(lower_ascii(val_to_str(v))))
                    _ => Err(ParseErr("TypeError"))
                }
            } else {
                Err(ParseErr("TypeError"))
            }
        }
        _ => Err(ParseErr("SyntaxError"))
    }
}

arg_as_num : List(ArgVal), U64 -> Try(I64, [ParseErr(Str)])
arg_as_num = |args, idx| match List.get(args, idx) {
    Ok(ASingle(Num(n))) => Ok(n)
    Ok(ASingle(Cycle)) => Err(ParseErr("#CYCLE!"))
    Ok(ASingle(ErrVal(m))) => Err(ParseErr(m))
    _ => Err(ParseErr("TypeError"))
}

flatten_nums : List(ArgVal) -> Try(List(I64), [ParseErr(Str)])
flatten_nums = |args| flatten_nums_loop(args, 0, List.len(args), [])

flatten_nums_loop : List(ArgVal), U64, U64, List(I64) -> Try(List(I64), [ParseErr(Str)])
flatten_nums_loop = |args, idx, len, acc| {
    if idx >= len {
        Ok(acc)
    } else {
        match List.get(args, idx) {
            Ok(ASingle(v)) => match push_cell_num(acc, v) {
                Ok(next) => flatten_nums_loop(args, idx + 1, len, next)
                Err(e) => Err(e)
            }
            Ok(ARange(vs)) => match push_cell_nums(acc, vs, 0, List.len(vs)) {
                Ok(next) => flatten_nums_loop(args, idx + 1, len, next)
                Err(e) => Err(e)
            }
            Err(_) => Ok(acc)
        }
    }
}

push_cell_nums : List(I64), List(CellVal), U64, U64 -> Try(List(I64), [ParseErr(Str)])
push_cell_nums = |acc, vs, idx, len| {
    if idx >= len {
        Ok(acc)
    } else {
        match List.get(vs, idx) {
            Ok(v) => match push_cell_num(acc, v) {
                Ok(next) => push_cell_nums(next, vs, idx + 1, len)
                Err(e) => Err(e)
            }
            Err(_) => Ok(acc)
        }
    }
}

push_cell_num : List(I64), CellVal -> Try(List(I64), [ParseErr(Str)])
push_cell_num = |acc, v| match v {
    Num(n) => Ok(List.append(acc, n))
    Empty => Ok(acc)
    Text(_) => Ok(acc)
    Cycle => Err(ParseErr("#CYCLE!"))
    ErrVal(m) => Err(ParseErr(m))
}

# --- Fixed-Point Arithmetic (scale = 1_000_000) ----------------------------

apply_binop : CellVal, CellVal, U8 -> Try(CellVal, [ParseErr(Str)])
apply_binop = |lhs, rhs, op| {
    match lhs {
        Cycle => Err(ParseErr("#CYCLE!"))
        ErrVal(m) => Err(ParseErr(m))
        Text(s1) => match rhs {
            Text(s2) => if op == 0 { Ok(Text("${s1}${s2}")) } else { Err(ParseErr("TypeError")) }
            _ => Err(ParseErr("TypeError"))
        }
        Num(a) => match rhs {
            Num(b) =>
                if op == 0 {
                    Ok(Num(a + b))
                } else if op == 1 {
                    Ok(Num(a - b))
                } else if op == 2 {
                    Ok(Num(mul_fp(a, b)))
                } else if op == 3 {
                    div_fp_val(a, b)
                } else {
                    mod_fp_val(a, b)
                }
            Cycle => Err(ParseErr("#CYCLE!"))
            ErrVal(m) => Err(ParseErr(m))
            _ => Err(ParseErr("TypeError"))
        }
        Empty => match rhs {
            Num(b) => apply_binop(Num(0), Num(b), op)
            _ => Err(ParseErr("TypeError"))
        }
    }
}

mul_fp : I64, I64 -> I64
mul_fp = |a, b| {
    neg = (a < 0) != (b < 0)
    aa = if a < 0 { 0 - a } else { a }
    bb = if b < 0 { 0 - b } else { b }
    qa = aa / fp_scale
    ra = aa % fp_scale
    qb = bb / fp_scale
    rb = bb % fp_scale
    mag = qa * bb + ra * qb + (ra * rb + 500_000) / fp_scale
    if neg { 0 - mag } else { mag }
}

div_fp_val : I64, I64 -> Try(CellVal, [ParseErr(Str)])
div_fp_val = |a, b| {
    if b == 0 {
        Err(ParseErr("ZeroDivisionError"))
    } else {
        neg = (a < 0) != (b < 0)
        aa = if a < 0 { 0 - a } else { a }
        bb = if b < 0 { 0 - b } else { b }
        whole = aa / bb
        rem0 = aa % bb
        frac = div_frac_digits(rem0, bb, 6, 0)
        mag = whole * fp_scale + frac
        Ok(Num(if neg { 0 - mag } else { mag }))
    }
}

div_frac_digits : I64, I64, U64, I64 -> I64
div_frac_digits = |rem, denom, left, acc| {
    if left == 0 {
        if rem * 2 >= denom { acc + 1 } else { acc }
    } else {
        scaled = rem * 10
        digit = scaled / denom
        next_rem = scaled % denom
        div_frac_digits(next_rem, denom, left - 1, acc * 10 + digit)
    }
}

mod_fp_val : I64, I64 -> Try(CellVal, [ParseErr(Str)])
mod_fp_val = |a, b| {
    if b == 0 {
        Err(ParseErr("ZeroDivisionError"))
    } else {
        aa = if a < 0 { 0 - a } else { a }
        bb = if b < 0 { 0 - b } else { b }
        rem = aa % bb
        Ok(Num(if a < 0 { 0 - rem } else { rem }))
    }
}

round_fp : I64, I64 -> I64
round_fp = |x, ndigits| {
    clamped = if ndigits < 0 { 0 } else if ndigits > 6 { 6 } else { ndigits }
    unit = pow10_i64(6 - clamped)
    neg = x < 0
    ax = if neg { 0 - x } else { x }
    rounded = ((ax + (unit / 2)) / unit) * unit
    if neg { 0 - rounded } else { rounded }
}

pow10_i64 : I64 -> I64
pow10_i64 = |n| match n {
    0 => 1
    1 => 10
    2 => 100
    3 => 1_000
    4 => 10_000
    5 => 100_000
    _ => 1_000_000
}

parse_fp_bytes : List(U8), U64, U64 -> Try(I64, [BadNum])
parse_fp_bytes = |bytes, start, end_i| {
    if start >= end_i {
        Err(BadNum)
    } else {
        first = byte_at(bytes, start)
        neg = first == 45
        idx0 = if first == 45 or first == 43 { start + 1 } else { start }
        if idx0 >= end_i {
            Err(BadNum)
        } else {
            parse_fp_whole(bytes, idx0, end_i, 0, Bool.False, neg)
        }
    }
}

parse_fp_whole : List(U8), U64, U64, I64, Bool, Bool -> Try(I64, [BadNum])
parse_fp_whole = |bytes, idx, end_i, whole, saw_digit, neg| {
    if idx >= end_i {
        if saw_digit {
            mag = whole * fp_scale
            Ok(if neg { 0 - mag } else { mag })
        } else {
            Err(BadNum)
        }
    } else {
        b = byte_at(bytes, idx)
        if is_digit(b) {
            parse_fp_whole(bytes, idx + 1, end_i, whole * 10 + (b - 48).to_i64(), Bool.True, neg)
        } else if b == 46 {
            parse_fp_frac(bytes, idx + 1, end_i, whole, 0, 0, saw_digit, neg)
        } else {
            Err(BadNum)
        }
    }
}

parse_fp_frac : List(U8), U64, U64, I64, I64, U64, Bool, Bool -> Try(I64, [BadNum])
parse_fp_frac = |bytes, idx, end_i, whole, frac, digits, saw_any, neg| {
    if idx >= end_i {
        if saw_any or digits > 0 {
            scaled_frac = pad_frac(frac, digits)
            mag = whole * fp_scale + scaled_frac
            Ok(if neg { 0 - mag } else { mag })
        } else {
            Err(BadNum)
        }
    } else {
        b = byte_at(bytes, idx)
        if is_digit(b) {
            next_frac = if digits < 6 { frac * 10 + (b - 48).to_i64() } else { frac }
            next_digits = if digits < 6 { digits + 1 } else { digits }
            parse_fp_frac(bytes, idx + 1, end_i, whole, next_frac, next_digits, Bool.True, neg)
        } else {
            Err(BadNum)
        }
    }
}

pad_frac : I64, U64 -> I64
pad_frac = |frac, digits|
    if digits >= 6 { frac } else { pad_frac(frac * 10, digits + 1) }

format_fp : I64 -> Str
format_fp = |n| {
    if n == 0 {
        "0"
    } else {
        neg = n < 0
        an = if neg { 0 - n } else { n }
        whole = an / fp_scale
        frac = an % fp_scale
        sign = if neg { "-" } else { "" }
        if frac == 0 {
            "${sign}${I64.to_str(whole)}"
        } else {
            frac_s = trim_trailing_zeros(pad6(I64.to_str(frac)))
            "${sign}${I64.to_str(whole)}.${frac_s}"
        }
    }
}

pad6 : Str -> Str
pad6 = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if len >= 6 {
        bytes_to_str(bytes)
    } else {
        zeros = List.repeat(48.U8, 6 - len)
        bytes_to_str(List.concat(zeros, bytes))
    }
}

trim_trailing_zeros : Str -> Str
trim_trailing_zeros = |s| {
    bytes = Str.to_utf8(s)
    end_i = trim_tz_loop(bytes, List.len(bytes))
    bytes_to_str(List.sublist(bytes, { start: 0, len: end_i }))
}

trim_tz_loop : List(U8), U64 -> U64
trim_tz_loop = |bytes, end_i|
    if end_i > 1 and byte_at(bytes, end_i - 1) == 48 { trim_tz_loop(bytes, end_i - 1) } else { end_i }

val_to_str : CellVal -> Str
val_to_str = |v| match v {
    Num(n) => format_fp(n)
    Text(s) => s
    Cycle => "#CYCLE!"
    ErrVal(msg) => "#ERR: ${msg}"
    Empty => ""
}

val_to_json : CellVal -> RocJson
val_to_json = |v| match v {
    Num(n) => RocJson.Number(format_fp(n))
    Text(s) => RocJson.String(s)
    Cycle => RocJson.String("#CYCLE!")
    ErrVal(msg) => RocJson.String("#ERR: ${msg}")
    Empty => RocJson.String("")
}

# --- Cell Reference & Range Helpers (A1..Z99) ------------------------------

parse_cell_coord : Str -> Try({ col : U8, row : U64 }, [InvalidCell])
parse_cell_coord = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if len < 2 or len > 3 {
        Err(InvalidCell)
    } else {
        c0 = upper_byte(byte_at(bytes, 0))
        if c0 < 65 or c0 > 90 {
            Err(InvalidCell)
        } else {
            d1 = byte_at(bytes, 1)
            if d1 < 49 or d1 > 57 {
                Err(InvalidCell)
            } else if len == 2 {
                Ok({ col: c0, row: (d1 - 48).to_u64() })
            } else {
                d2 = byte_at(bytes, 2)
                if d2 < 48 or d2 > 57 {
                    Err(InvalidCell)
                } else {
                    row = (d1 - 48).to_u64() * 10 + (d2 - 48).to_u64()
                    Ok({ col: c0, row: row })
                }
            }
        }
    }
}

coord_to_id : U8, U64 -> Str
coord_to_id = |col, row| "${bytes_to_str([col])}${U64.to_str(row)}"

normalize_cell_id : Str -> Str
normalize_cell_id = |s| match parse_cell_coord(s) {
    Ok(c) => coord_to_id(c.col, c.row)
    Err(_) => ""
}

expand_range_ids : Str, Str -> List(Str)
expand_range_ids = |a, b| match parse_cell_coord(a) {
    Err(_) => []
    Ok(c1) => match parse_cell_coord(b) {
        Err(_) => []
        Ok(c2) => {
            lo_c = if c1.col <= c2.col { c1.col } else { c2.col }
            hi_c = if c1.col >= c2.col { c1.col } else { c2.col }
            lo_r = if c1.row <= c2.row { c1.row } else { c2.row }
            hi_r = if c1.row >= c2.row { c1.row } else { c2.row }
            expand_cols(lo_c, hi_c, lo_r, hi_r, [])
        }
    }
}

expand_cols : U8, U8, U64, U64, List(Str) -> List(Str)
expand_cols = |col, hi_c, lo_r, hi_r, acc| {
    if col > hi_c {
        acc
    } else {
        next_acc = expand_rows(col, lo_r, hi_r, acc)
        if col == 255 { next_acc } else { expand_cols(col + 1, hi_c, lo_r, hi_r, next_acc) }
    }
}

expand_rows : U8, U64, U64, List(Str) -> List(Str)
expand_rows = |col, row, hi_r, acc| {
    if row > hi_r {
        acc
    } else {
        expand_rows(col, row + 1, hi_r, List.append(acc, coord_to_id(col, row)))
    }
}

cell_sort_key : Str -> U64
cell_sort_key = |id| match parse_cell_coord(id) {
    Ok(c) => c.col.to_u64() * 1000 + c.row
    Err(_) => 999999
}

sort_raw_cells : List(RawCell) -> List(RawCell)
sort_raw_cells = |cells| List.fold(cells, [], insert_raw_sorted)

insert_raw_sorted : List(RawCell), RawCell -> List(RawCell)
insert_raw_sorted = |sorted, item| insert_raw_loop(sorted, item, 0, List.len(sorted), [])

insert_raw_loop : List(RawCell), RawCell, U64, U64, List(RawCell) -> List(RawCell)
insert_raw_loop = |sorted, item, idx, len, acc| {
    if idx >= len {
        List.append(acc, item)
    } else {
        match List.get(sorted, idx) {
            Ok(cur) =>
                if cell_sort_key(item.id) < cell_sort_key(cur.id) {
                    rest = List.sublist(sorted, { start: idx, len: len - idx })
                    List.concat(List.append(acc, item), rest)
                } else {
                    insert_raw_loop(sorted, item, idx + 1, len, List.append(acc, cur))
                }
            Err(_) => List.append(acc, item)
        }
    }
}

upsert_raw_pair : List(RawCell), Str, Str -> List(RawCell)
upsert_raw_pair = |cells, id, expr| {
    if List.any(cells, |c| c.id == id) {
        List.map(cells, |c| if c.id == id { { id: id, expr: expr } } else { c })
    } else {
        List.append(cells, { id: id, expr: expr })
    }
}

lookup_val : List(CellEntry), Str -> CellVal
lookup_val = |cells, id| match List.find_first(cells, |c| c.id == id) {
    Ok(c) => c.val
    Err(_) => Empty
}

# --- Semantic UI View, Layout, Stdio View ----------------------------------

view : Model -> Str
view = |model| layout(model, 120, 40)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    header_row = Ui.row([
        Ui.header_cell("Cell"),
        Ui.header_cell("Formula"),
        Ui.header_cell("Value"),
        Ui.header_cell("Deps"),
    ])
    data_rows = List.map(model.cells, |c| {
        Ui.row([
            Ui.data_cell(c.id),
            Ui.data_cell(c.expr),
            Ui.data_cell(val_to_str(c.val)),
            Ui.data_cell(Str.join_with(c.deps, ",")),
        ])
    })
    grid_table = Ui.table("Spreadsheet", List.concat([header_row], data_rows))
    formula_form = Ui.form("set_cell", [
        Ui.field("text", "Cell (A1..Z99)", "cell", "A1"),
        Ui.field("text", "Formula or Value", "expr", "=sum(A1:A3)"),
        Ui.button("SET", "Set Cell"),
    ])
    status = Ui.status_bar_text(
        "Sheets",
        "cells=${U64.to_str(List.len(model.cells))} order=${Str.join_with(model.eval_order, ",")} vp=${U64.to_str(width)}x${U64.to_str(height)} | ${model.last_reply}",
    )
    doc = Ui.doc(
        "Sheets (Excel-but-Python)",
        Ui.document([
            Ui.page("Sheets", [
                Ui.heading(1, "Sheets (Excel-but-Python)"),
                Ui.panel("Grid", [grid_table]),
                Ui.panel("Formula Bar", [formula_form]),
                status,
            ]),
        ]),
        [
            Ui.action("eval", "EVAL", "Recalculate"),
            Ui.action("list", "LIST", "List Cells"),
            Ui.action("clear", "CLEAR", "Clear Sheet"),
        ],
    )
    Ui.render_json(doc)
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_lines(model.stdio_lines)

# --- Records, Snapshot, Restore (RocJson.encode) ---------------------------

records : Model -> Str
records = |model| {
    values_obj = List.map(model.cells, |c| { key: c.id, value: val_to_json(c.val) })
    cells_arr = List.map(model.cells, |c| {
        RocJson.Object([
            { key: "id", value: RocJson.String(c.id) },
            { key: "expr", value: RocJson.String(c.expr) },
            { key: "value", value: val_to_json(c.val) },
            { key: "deps", value: RocJson.Array(List.map(c.deps, |s| RocJson.String(s))) },
        ])
    })
    encode_json_safe(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("sheets") },
            { key: "ok", value: RocJson.Bool(Bool.True) },
            { key: "eval_order", value: RocJson.Array(List.map(model.eval_order, |s| RocJson.String(s))) },
            { key: "values", value: RocJson.Object(values_obj) },
            { key: "cells", value: RocJson.Array(cells_arr) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_reply", value: RocJson.String(model.last_reply) },
        ]),
    )
}

snapshot : Model -> Str
snapshot = |model| {
    cells_arr = List.map(model.cells, |c| {
        RocJson.Object([
            { key: "id", value: RocJson.String(c.id) },
            { key: "expr", value: RocJson.String(c.expr) },
        ])
    })
    encode_json_safe(
        RocJson.Object([
            { key: "v", value: RocJson.String("SH1") },
            { key: "cells", value: RocJson.Array(cells_arr) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_reply", value: RocJson.String(model.last_reply) },
            { key: "stdio_lines", value: RocJson.Array(List.map(model.stdio_lines, |s| RocJson.String(s))) },
        ]),
    )
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(doc) =>
            if json_str_or(doc, "v", "") != "SH1" {
                init(0)
            } else {
                raw_cells = List.fold(json_arr_or(doc, "cells"), [], |acc, item| {
                    cid = normalize_cell_id(json_str_or(item, "id", ""))
                    if cid == "" {
                        acc
                    } else {
                        upsert_raw_pair(acc, cid, json_str_or(item, "expr", ""))
                    }
                })
                evaled = evaluate_sheet(raw_cells)
                reply = json_str_or(doc, "last_reply", "RESTORED")
                lines = List.map(json_arr_or(doc, "stdio_lines"), |it| match RocJson.as_string(it) {
                    Ok(s) => s
                    Err(_) => ""
                })
                stdio_lines = if List.is_empty(lines) { [reply] } else { lines }
                {
                    cells: evaled.cells,
                    eval_order: evaled.order,
                    steps: json_u64_or(doc, "steps", 0),
                    last_reply: reply,
                    stdio_lines: stdio_lines,
                }
            }
    }
}

# --- Wasm32-Safe Helpers ---------------------------------------------------

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => match U64.from_str(s) {
            Ok(n) => n
            Err(_) => fallback
        }
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_arr_or : RocJson, Str -> List(RocJson)
json_arr_or = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(xs) => xs
        Err(_) => []
    }
    Err(_) => []
}

token_at : List(Token), U64 -> Token
token_at = |toks, idx| List.get(toks, idx) ?? TInvalid

add_unique_str : List(Str), Str -> List(Str)
add_unique_str = |xs, s| if List.any(xs, |x| x == s) { xs } else { List.append(xs, s) }

add_unique_strs : List(Str), List(Str) -> List(Str)
add_unique_strs = |acc, items| List.fold(items, acc, add_unique_str)

split_first_word : Str -> { first : Str, rest : Str }
split_first_word = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_sp(bytes, 0, len)
    i1 = skip_non_sp(bytes, i0, len)
    first = if i1 > i0 { bytes_to_str(List.sublist(bytes, { start: i0, len: i1 - i0 })) } else { "" }
    i2 = skip_sp(bytes, i1, len)
    rest = if i2 < len { bytes_to_str(List.sublist(bytes, { start: i2, len: len - i2 })) } else { "" }
    { first: first, rest: rest }
}

skip_sp : List(U8), U64, U64 -> U64
skip_sp = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == 32 or byte_at(bytes, idx) == 9 { skip_sp(bytes, idx + 1, len) } else { idx }

skip_non_sp : List(U8), U64, U64 -> U64
skip_non_sp = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) != 32 and byte_at(bytes, idx) != 9 { skip_non_sp(bytes, idx + 1, len) } else { idx }

trim_spaces_str : Str -> Str
trim_spaces_str = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_sp(bytes, 0, len)
    i1 = trim_sp_end(bytes, len)
    if i0 >= i1 { "" } else { bytes_to_str(List.sublist(bytes, { start: i0, len: i1 - i0 })) }
}

trim_sp_end : List(U8), U64 -> U64
trim_sp_end = |bytes, end_i|
    if end_i > 0 and (byte_at(bytes, end_i - 1) == 32 or byte_at(bytes, end_i - 1) == 9) { trim_sp_end(bytes, end_i - 1) } else { end_i }

drop_prefix_bytes : Str, U64 -> Str
drop_prefix_bytes = |s, n| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if n >= len { "" } else { bytes_to_str(List.sublist(bytes, { start: n, len: len - n })) }
}

upper_byte : U8 -> U8
upper_byte = |b| if b >= 97 and b <= 122 { b - 32 } else { b }

lower_byte : U8 -> U8
lower_byte = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

upper_ascii : Str -> Str
upper_ascii = |s| bytes_to_str(List.map(Str.to_utf8(s), upper_byte))

lower_ascii : Str -> Str
lower_ascii = |s| bytes_to_str(List.map(Str.to_utf8(s), lower_byte))

lowercase_bytes : List(U8) -> List(U8)
lowercase_bytes = |bs| List.map(bs, lower_byte)

is_digit : U8 -> Bool
is_digit = |b| b >= 48 and b <= 57

is_ident_start : U8 -> Bool
is_ident_start = |b| (b >= 65 and b <= 90) or (b >= 97 and b <= 122) or b == 95

is_ident_char : U8 -> Bool
is_ident_char = |b| is_ident_start(b) or is_digit(b)

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# --- Unit Expect Tests -----------------------------------------------------

expect {
    # Default seeded cells compute SUM and ROUND reactively
    m0 = init(0)
    b1 = val_to_str(lookup_val(m0.cells, "B1"))
    b2 = val_to_str(lookup_val(m0.cells, "B2"))
    b1 == "60" and b2 == "90"
}

expect {
    # Reactive recalculation when upstream A2 changes from 20 to 40
    m0 = init(0)
    m1 = update(m0, 1, "SET A2 40")
    m2 = update(m1, 1, "GET B1")
    m3 = update(m2, 1, "GET B2")
    m1.last_reply == "SET_OK A2=40" and m2.last_reply == "VAL B1=80" and m3.last_reply == "VAL B2=120"
}

expect {
    # Built-in functions: AVG, MIN, MAX, COUNT, ABS, LEN, UPPER, LOWER, arithmetic & precedence
    m0 = update(init(0), 1, "CLEAR")
    m1 = update(m0, 1, "SET A1 10")
    m2 = update(m1, 1, "SET A2 20")
    m3 = update(m2, 1, "SET A3 30")
    m4 = update(m3, 1, "SET B1 =AVG(A1:A3)")
    m5 = update(m4, 1, "SET B2 =MIN(A1:A3) + MAX(A1:A3) * 2")
    m6 = update(m5, 1, "SET B3 =COUNT(A1:A3)")
    m7 = update(m6, 1, "SET B4 =ABS(-7) + (10 % 3)")
    m8 = update(m7, 1, "SET C1 =UPPER(\"hello\")")
    m9 = update(m8, 1, "SET C2 =LOWER(\"WORLD\")")
    m10 = update(m9, 1, "SET C3 =LEN(\"sheets\")")
    val_to_str(lookup_val(m10.cells, "B1")) == "20"
        and val_to_str(lookup_val(m10.cells, "B2")) == "70"
        and val_to_str(lookup_val(m10.cells, "B3")) == "3"
        and val_to_str(lookup_val(m10.cells, "B4")) == "8"
        and val_to_str(lookup_val(m10.cells, "C1")) == "HELLO"
        and val_to_str(lookup_val(m10.cells, "C2")) == "world"
        and val_to_str(lookup_val(m10.cells, "C3")) == "6"
}

expect {
    # Direct and indirect #CYCLE! detection with isolated healthy sibling cells
    m0 = update(init(0), 1, "CLEAR")
    m1 = update(m0, 1, "SET A1 =A1")
    m2 = update(m1, 1, "SET B1 =B2")
    m3 = update(m2, 1, "SET B2 =B1")
    m4 = update(m3, 1, "SET E1 7")
    m5 = update(m4, 1, "SET E2 =E1 * 6")
    val_to_str(lookup_val(m5.cells, "A1")) == "#CYCLE!"
        and val_to_str(lookup_val(m5.cells, "B1")) == "#CYCLE!"
        and val_to_str(lookup_val(m5.cells, "B2")) == "#CYCLE!"
        and val_to_str(lookup_val(m5.cells, "E2")) == "42"
}

expect {
    # Isolated cell errors (ZeroDivisionError, SyntaxError) do not break healthy cells
    m0 = update(init(0), 1, "CLEAR")
    m1 = update(m0, 1, "SET C1 =1/0")
    m2 = update(m1, 1, "SET C2 =bad((")
    m3 = update(m2, 1, "SET E1 7")
    m4 = update(m3, 1, "SET E2 =E1 * 6")
    val_to_str(lookup_val(m4.cells, "C1")) == "#ERR: ZeroDivisionError"
        and val_to_str(lookup_val(m4.cells, "C2")) == "#ERR: SyntaxError"
        and val_to_str(lookup_val(m4.cells, "E2")) == "42"
}

expect {
    # Ambient Python sandbox refusal
    m0 = update(init(0), 1, "CLEAR")
    m1 = update(m0, 1, "SET D1 =__import__(\"os\").system(\"id\")")
    m2 = update(m1, 1, "SET D2 =open(\"/etc/passwd\").read()")
    m3 = update(m2, 1, "SET D3 =subprocess.run([\"id\"])")
    m4 = update(m3, 1, "SET D4 =socket.socket()")
    m5 = update(m4, 1, "SET D5 =import os")
    m6 = update(m5, 1, "SET D6 =eval(\"1+1\")")
    m7 = update(m6, 1, "SET D7 =exec(\"x=1\")")
    m8 = update(m7, 1, "SET D8 =sys.exit(0)")
    m9 = update(m8, 1, "SET D9 =__builtins__")
    val_to_str(lookup_val(m9.cells, "D1")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D2")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D3")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D4")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D5")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D6")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D7")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D8")) == "#ERR: sandbox_forbidden"
        and val_to_str(lookup_val(m9.cells, "D9")) == "#ERR: sandbox_forbidden"
}

expect {
    # Snapshot / restore round-trip and garbage totality + Semantic JSON + 0-ESC stdio
    m0 = init(0)
    m1 = update(m0, 1, "SET A2 40")
    s1 = snapshot(m1)
    r1 = restore(s1)
    bad = restore("<<<not-json-garbage>>>")
    v = view(r1)
    st = stdio_view(r1)
    snapshot(r1) == s1
        and records(r1) == records(m1)
        and view(r1) == view(m1)
        and bad.steps == 0
        and val_to_str(lookup_val(bad.cells, "B1")) == "60"
        and Str.contains(v, "\"kind\":\"semantic\"")
        and !Line.has_escape(st)
        and wants(m1) == "{}"
}

expect {
    # A blank interior cell is part of a two-dimensional dependency range
    # even when its endpoints are reversed.
    a = update(update(init(0), 1, "CLEAR"), 1, "SET A1 2")
    b = update(a, 1, "SET B3 8")
    c = update(b, 1, "SET D1 =SUM(B3:A1)")
    d = update(c, 1, "SET D2 =COUNT(B3:A1)")
    sparse = update(d, 1, "SET D3 =SUM(A1:B3)")
    filled = update(sparse, 1, "SET A2 5")
    resumed = restore(snapshot(filled))
    val_to_str(lookup_val(sparse.cells, "D1")) == "10"
        and val_to_str(lookup_val(sparse.cells, "D2")) == "2"
        and val_to_str(lookup_val(sparse.cells, "D3")) == "10"
        and val_to_str(lookup_val(filled.cells, "D1")) == "15"
        and val_to_str(lookup_val(filled.cells, "D2")) == "3"
        and val_to_str(lookup_val(filled.cells, "D3")) == "15"
        and records(resumed) == records(filled)
}

expect {
    blank = update(init(0), 1, "CLEAR")
    a = update(blank, 1, "SET A1 2")
    b = update(a, 1, "SET A2 8")
    sum = update(b, 1, "SET B1 =SUM(A1:A2)")
    ready = update(sum, 1, "SET B2 =COUNT(A1:A2)")
    removed = update(ready, 1, "UNSET a1")
    replay = update(removed, 1, "{\"cmd\":\"UNSET\",\"cell\":\"A1\"}")
    trimmed = update(replay, 1, "{\"cmd\":\"UNSET\",\"cell\":\"B2\"}")
    invalid = update(trimmed, 1, "UNSET Z100")
    resumed = restore(snapshot(trimmed))
    val_to_str(lookup_val(ready.cells, "B1")) == "10"
    and val_to_str(lookup_val(ready.cells, "B2")) == "2"
    and stdio_view(removed) == "UNSET_OK A1"
    and !List.any(removed.cells, |c| c.id == "A1")
    and val_to_str(lookup_val(removed.cells, "B1")) == "8"
    and val_to_str(lookup_val(removed.cells, "B2")) == "1"
    and replay.cells == removed.cells and replay.eval_order == removed.eval_order
    and !List.any(trimmed.cells, |c| c.id == "B2")
    and invalid.last_reply == "ERR: invalid_cell" and invalid.cells == trimmed.cells
    and records(resumed) == records(trimmed)
}
