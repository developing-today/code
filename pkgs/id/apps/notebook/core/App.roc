import lib.Line
import lib.RocJson
import lib.Ui

## Jupyter .ipynb v4 + Roclet Reactive DAG Notebook in pure Roc.
##
## Features:
## - Markdown & code cells with explicit `deps` and automatic variable dependency
##   detection (`result = base * 2` automatically depends on `base = 21`).
## - Roclet topological DAG execution (independent of document order) and `ipynb`
##   sequential mode, both with monotonic `execution_count` (`1`, `2`, ...).
## - Reactive cycle detection (`cycle_detected`, `cycle_nodes`).
## - Safe assignment & expression evaluator (`+`, `-`, `*`, `/`, `%`, `sum`,
##   `round`, `abs`, `min`, `max`, `len`, list literals) with Jupyter v4 error
##   isolation (`ZeroDivisionError`, `SandboxError`, `SyntaxError`, `NameError`).
## - Exports to `.ipynb` (nbformat 4), `.html` (`<!doctype html>...`), and
##   `.roc` (`app [main]...`), plus `import_ipynb <json>`.

NbVal : [VNum(I64), VText(Str), VList(List(I64))]

CellOutput : [
    ExecResult({ execution_count : U64, text_plain : Str }),
    ErrOutput({ ename : Str, evalue : Str, traceback : List(Str) }),
]

NbCell : {
    id : Str,
    cell_type : Str,
    source : Str,
    deps : List(Str),
    auto_deps : List(Str),
    execution_count : U64,
    outputs : List(CellOutput),
}

Model : {
    mode : Str,
    cells : List(NbCell),
    execution_order : List(Str),
    cycle_detected : Bool,
    cycle_nodes : List(Str),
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
    TLBracket,
    TRBracket,
    TComma,
    TEq,
    TInvalid,
]

VarBinding : { name : Str, val : NbVal }

EvalRes : Try({ val : NbVal, next : U64 }, [EvalErr({ ename : Str, evalue : Str })])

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

RawNbCell : {
    id : Str,
    cell_type : Str,
    source : Str,
    deps : List(Str),
}

init : U64 -> Model
init = |_seed| {
    seeded = [
        { id: "c_md", cell_type: "markdown", source: "# Reactive Notebook", deps: [] },
        { id: "c_derived", cell_type: "code", source: "result = base * 2", deps: [] },
        { id: "c_base", cell_type: "code", source: "base = 21", deps: [] },
    ]
    executed = run_notebook("roclet", seeded)
    reply = "READY notebook mode=roclet cells=3 order=${Str.join_with(executed.order, ",")}"
    {
        mode: "roclet",
        cells: executed.cells,
        execution_order: executed.order,
        cycle_detected: executed.cycle_detected,
        cycle_nodes: executed.cycle_nodes,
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
    } else {
        split0 = split_first_word(clean)
        cmd = lower_ascii(split0.first)
        match cmd {
            "" => model
            "mode" => {
                m = lower_ascii(split_first_word(split0.rest).first)
                next_mode = if m == "ipynb" { "ipynb" } else { "roclet" }
                executed = run_notebook(next_mode, to_raw_cells(model.cells))
                reply = "MODE ${next_mode} order=${Str.join_with(executed.order, ",")}"
                {
                    mode: next_mode,
                    cells: executed.cells,
                    execution_order: executed.order,
                    cycle_detected: executed.cycle_detected,
                    cycle_nodes: executed.cycle_nodes,
                    steps: model.steps + 1,
                    last_reply: reply,
                    stdio_lines: [reply],
                }
            }
            "add_md" => {
                split1 = split_first_word(split0.rest)
                cid = split1.first
                src = split1.rest
                if cid == "" {
                    err_model(model, "ERR: missing_cell_id")
                } else {
                    raws = upsert_raw_cell(to_raw_cells(model.cells), { id: cid, cell_type: "markdown", source: src, deps: [] })
                    executed = run_notebook(model.mode, raws)
                    reply = "ADDED_MD ${cid}"
                    {
                        mode: model.mode,
                        cells: executed.cells,
                        execution_order: executed.order,
                        cycle_detected: executed.cycle_detected,
                        cycle_nodes: executed.cycle_nodes,
                        steps: model.steps + 1,
                        last_reply: reply,
                        stdio_lines: [reply],
                    }
                }
            }
            "add_code" => {
                split1 = split_first_word(split0.rest)
                cid = split1.first
                src = split1.rest
                if cid == "" {
                    err_model(model, "ERR: missing_cell_id")
                } else {
                    existing_deps = existing_cell_deps(model.cells, cid)
                    raws = upsert_raw_cell(to_raw_cells(model.cells), { id: cid, cell_type: "code", source: src, deps: existing_deps })
                    executed = run_notebook(model.mode, raws)
                    reply = "ADDED_CODE ${cid}"
                    {
                        mode: model.mode,
                        cells: executed.cells,
                        execution_order: executed.order,
                        cycle_detected: executed.cycle_detected,
                        cycle_nodes: executed.cycle_nodes,
                        steps: model.steps + 1,
                        last_reply: reply,
                        stdio_lines: [reply],
                    }
                }
            }
            "dep" => {
                split1 = split_first_word(split0.rest)
                cid = split1.first
                dep_id = split_first_word(split1.rest).first
                if cid == "" or dep_id == "" {
                    err_model(model, "ERR: missing_dep_args")
                } else {
                    raws = add_dep_to_raw(to_raw_cells(model.cells), cid, dep_id)
                    executed = run_notebook(model.mode, raws)
                    reply = "DEP_OK ${cid}->${dep_id}"
                    {
                        mode: model.mode,
                        cells: executed.cells,
                        execution_order: executed.order,
                        cycle_detected: executed.cycle_detected,
                        cycle_nodes: executed.cycle_nodes,
                        steps: model.steps + 1,
                        last_reply: reply,
                        stdio_lines: [reply],
                    }
                }
            }
            "run" => {
                executed = run_notebook(model.mode, to_raw_cells(model.cells))
                cyc_s = if executed.cycle_detected { "true" } else { "false" }
                reply = "RUN_OK mode=${model.mode} order=${Str.join_with(executed.order, ",")} cycle=${cyc_s}"
                {
                    mode: model.mode,
                    cells: executed.cells,
                    execution_order: executed.order,
                    cycle_detected: executed.cycle_detected,
                    cycle_nodes: executed.cycle_nodes,
                    steps: model.steps + 1,
                    last_reply: reply,
                    stdio_lines: [reply],
                }
            }
            "export" => {
                fmt = lower_ascii(split_first_word(split0.rest).first)
                if fmt == "ipynb" {
                    out = export_ipynb(model)
                    {
                        mode: model.mode,
                        cells: model.cells,
                        execution_order: model.execution_order,
                        cycle_detected: model.cycle_detected,
                        cycle_nodes: model.cycle_nodes,
                        steps: model.steps + 1,
                        last_reply: out,
                        stdio_lines: [out],
                    }
                } else if fmt == "html" {
                    out = export_html(model)
                    {
                        mode: model.mode,
                        cells: model.cells,
                        execution_order: model.execution_order,
                        cycle_detected: model.cycle_detected,
                        cycle_nodes: model.cycle_nodes,
                        steps: model.steps + 1,
                        last_reply: out,
                        stdio_lines: [out],
                    }
                } else if fmt == "roc" {
                    out = export_roc(model)
                    lines = split_lines_str(out)
                    {
                        mode: model.mode,
                        cells: model.cells,
                        execution_order: model.execution_order,
                        cycle_detected: model.cycle_detected,
                        cycle_nodes: model.cycle_nodes,
                        steps: model.steps + 1,
                        last_reply: out,
                        stdio_lines: lines,
                    }
                } else {
                    err_model(model, "ERR: unknown_export_format")
                }
            }
            "import_ipynb" => apply_import_ipynb(model, split0.rest)
            "graph" => {
                sub = lower_ascii(split_first_word(split0.rest).first)
                if sub == "export" {
                    exported = graph_records_of(model)
                    reply = if exported == "" { "GRAPH_EXPORT empty" } else { exported }
                    {
                        mode: model.mode,
                        cells: model.cells,
                        execution_order: model.execution_order,
                        cycle_detected: model.cycle_detected,
                        cycle_nodes: model.cycle_nodes,
                        steps: model.steps + 1,
                        last_reply: reply,
                        stdio_lines: if exported == "" { [reply] } else { split_lines_str(exported) },
                    }
                } else if sub == "" {
                    dep_count = List.fold(model.cells, 0, |acc, c| acc + List.len(add_unique_strs(c.deps, c.auto_deps)))
                    reply = "GRAPH cells=${U64.to_str(List.len(model.cells))} deps=${U64.to_str(dep_count)}"
                    {
                        mode: model.mode,
                        cells: model.cells,
                        execution_order: model.execution_order,
                        cycle_detected: model.cycle_detected,
                        cycle_nodes: model.cycle_nodes,
                        steps: model.steps + 1,
                        last_reply: reply,
                        stdio_lines: [reply],
                    }
                } else {
                    err_model(model, "ERR: usage: graph [export]")
                }
            }
            "clear" => {
                {
                    mode: model.mode,
                    cells: [],
                    execution_order: [],
                    cycle_detected: Bool.False,
                    cycle_nodes: [],
                    steps: model.steps + 1,
                    last_reply: "CLEARED",
                    stdio_lines: ["CLEARED"],
                }
            }
            "quit" => {
                {
                    mode: model.mode,
                    cells: model.cells,
                    execution_order: model.execution_order,
                    cycle_detected: model.cycle_detected,
                    cycle_nodes: model.cycle_nodes,
                    steps: model.steps + 1,
                    last_reply: "BYE",
                    stdio_lines: ["BYE"],
                }
            }
            "help" => {
                msg = "COMMANDS: mode <roclet|ipynb> | add_md <id> <src> | add_code <id> <src> | dep <id> <dep> | run | export <ipynb|html|roc> | import_ipynb <json> | graph [export] | clear | quit"
                err_model(model, msg)
            }
            _ => err_model(model, "ERR: unknown_command")
        }
    }
}

err_model : Model, Str -> Model
err_model = |model, msg| {
    mode: model.mode,
    cells: model.cells,
    execution_order: model.execution_order,
    cycle_detected: model.cycle_detected,
    cycle_nodes: model.cycle_nodes,
    steps: model.steps + 1,
    last_reply: msg,
    stdio_lines: [msg],
}

apply_import_ipynb : Model, Str -> Model
apply_import_ipynb = |model, json_text| {
    match RocJson.decode(json_text) {
        Err(_) => err_model(model, "ERR: invalid_ipynb_json")
        Ok(doc) => {
            arr = json_arr_or(doc, "cells")
            raws = parse_ipynb_cells(arr, 0, List.len(arr), [])
            executed = run_notebook(model.mode, raws)
            reply = "IMPORT_OK cells=${U64.to_str(List.len(executed.cells))} order=${Str.join_with(executed.order, ",")}"
            {
                mode: model.mode,
                cells: executed.cells,
                execution_order: executed.order,
                cycle_detected: executed.cycle_detected,
                cycle_nodes: executed.cycle_nodes,
                steps: model.steps + 1,
                last_reply: reply,
                stdio_lines: [reply],
            }
        }
    }
}

parse_ipynb_cells : List(RocJson), U64, U64, List(RawNbCell) -> List(RawNbCell)
parse_ipynb_cells = |arr, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        match List.get(arr, idx) {
            Err(_) => acc
            Ok(item) => {
                raw_id = json_str_or(item, "id", "")
                cid = if raw_id == "" { "cell_${U64.to_str(idx + 1)}" } else { raw_id }
                raw_ct = lower_ascii(json_str_or(item, "cell_type", "code"))
                ct = if raw_ct == "markdown" { "markdown" } else { "code" }
                src = parse_ipynb_source(item)
                deps = List.fold(json_arr_or(item, "deps"), [], |ds, d| match RocJson.as_string(d) {
                    Ok(s) => add_unique_str(ds, s)
                    Err(_) => ds
                })
                entry = { id: cid, cell_type: ct, source: src, deps: deps }
                parse_ipynb_cells(arr, idx + 1, len, List.append(acc, entry))
            }
        }
    }
}

parse_ipynb_source : RocJson -> Str
parse_ipynb_source = |item| match RocJson.get(item, "source") {
    Err(_) => ""
    Ok(v) => match v {
        String(s) => s
        Array(lines) => {
            parts = List.map(lines, |it| match RocJson.as_string(it) {
                Ok(s) => s
                Err(_) => ""
            })
            Str.join_with(parts, "\n")
        }
        _ => ""
    }
}

to_raw_cells : List(NbCell) -> List(RawNbCell)
to_raw_cells = |cells| List.map(cells, |c| { id: c.id, cell_type: c.cell_type, source: c.source, deps: c.deps })

existing_cell_deps : List(NbCell), Str -> List(Str)
existing_cell_deps = |cells, cid| match List.find_first(cells, |c| c.id == cid) {
    Ok(c) => c.deps
    Err(_) => []
}

upsert_raw_cell : List(RawNbCell), RawNbCell -> List(RawNbCell)
upsert_raw_cell = |cells, entry| {
    if List.any(cells, |c| c.id == entry.id) {
        List.map(cells, |c| if c.id == entry.id { entry } else { c })
    } else {
        List.append(cells, entry)
    }
}

add_dep_to_raw : List(RawNbCell), Str, Str -> List(RawNbCell)
add_dep_to_raw = |cells, cid, dep_id| {
    List.map(cells, |c| {
        if c.id == cid {
            { id: c.id, cell_type: c.cell_type, source: c.source, deps: add_unique_str(c.deps, dep_id) }
        } else {
            c
        }
    })
}

# --- Reactive DAG Dependency Analysis & Execution --------------------------

AnalyzedCell : {
    raw : RawNbCell,
    defines : List(Str),
    uses : List(Str),
    auto_deps : List(Str),
    all_deps : List(Str),
}

ExecRecord : {
    id : Str,
    execution_count : U64,
    outputs : List(CellOutput),
}

run_notebook : Str, List(RawNbCell) -> { cells : List(NbCell), order : List(Str), cycle_detected : Bool, cycle_nodes : List(Str) }
run_notebook = |mode, raws| {
    code_ids = List.fold(raws, [], |acc, r| if r.cell_type == "code" { List.append(acc, r.id) } else { acc })
    # Step 1: extract defines/uses per cell
    prelim = List.map(raws, |r| {
        if r.cell_type == "code" {
            du = extract_cell_vars(r.source)
            { raw: r, defines: du.defines, uses: du.uses }
        } else {
            { raw: r, defines: [], uses: [] }
        }
    })
    # Step 2: compute automatic variable dependencies + combine with explicit deps
    analyzed = List.map(prelim, |p| {
        if p.raw.cell_type != "code" {
            { raw: p.raw, defines: [], uses: [], auto_deps: [], all_deps: [] }
        } else {
            auto = List.fold(p.uses, [], |acc, uvar| {
                List.fold(prelim, acc, |inner, other| {
                    if other.raw.cell_type == "code" and other.raw.id != p.raw.id and List.any(other.defines, |d| d == uvar) {
                        add_unique_str(inner, other.raw.id)
                    } else {
                        inner
                    }
                })
            })
            explicit_valid = List.keep_if(p.raw.deps, |d| List.any(code_ids, |x| x == d))
            merged = add_unique_strs(explicit_valid, auto)
            { raw: p.raw, defines: p.defines, uses: p.uses, auto_deps: auto, all_deps: merged }
        }
    })
    code_analyzed = List.keep_if(analyzed, |a| a.raw.cell_type == "code")
    schedule = if mode == "ipynb" {
        { order: code_ids, stalled: [] }
    } else {
        kahn_notebook(code_analyzed, [])
    }
    cycle_nodes = List.keep_if(schedule.stalled, |cid|
        match List.find_first(code_analyzed, |c| c.raw.id == cid) {
            Ok(c) => dependency_reaches(code_analyzed, cid, c.all_deps, [])
            Err(_) => Bool.False
        })
    cycle_detected = !List.is_empty(cycle_nodes)
    exec_res = execute_in_order(schedule.order, analyzed, [], [], 0)
    final_cells = List.map(analyzed, |a| {
        if a.raw.cell_type != "code" {
            {
                id: a.raw.id,
                cell_type: a.raw.cell_type,
                source: a.raw.source,
                deps: a.raw.deps,
                auto_deps: [],
                execution_count: 0,
                outputs: [],
            }
        } else if List.any(schedule.stalled, |cid| cid == a.raw.id) {
            is_member = List.any(cycle_nodes, |cid| cid == a.raw.id)
            ename = if is_member { "CycleError" } else { "DependencyError" }
            evalue = if is_member { "reactive dependency cycle detected" } else { "blocked by a reactive dependency cycle" }
            {
                id: a.raw.id,
                cell_type: a.raw.cell_type,
                source: a.raw.source,
                deps: a.raw.deps,
                auto_deps: a.auto_deps,
                execution_count: 0,
                outputs: [
                    ErrOutput({
                        ename: ename,
                        evalue: evalue,
                        traceback: [
                            "Traceback (most recent call last):",
                            "  Cell ${a.raw.id}: ${a.raw.source}",
                            "${ename}: ${evalue}",
                        ],
                    }),
                ],
            }
        } else {
            match List.find_first(exec_res.records, |rec| rec.id == a.raw.id) {
                Ok(rec) => {
                    id: a.raw.id,
                    cell_type: a.raw.cell_type,
                    source: a.raw.source,
                    deps: a.raw.deps,
                    auto_deps: a.auto_deps,
                    execution_count: rec.execution_count,
                    outputs: rec.outputs,
                }
                Err(_) => {
                    id: a.raw.id,
                    cell_type: a.raw.cell_type,
                    source: a.raw.source,
                    deps: a.raw.deps,
                    auto_deps: a.auto_deps,
                    execution_count: 0,
                    outputs: [],
                }
            }
        }
    })
    {
        cells: final_cells,
        order: schedule.order,
        cycle_detected: cycle_detected,
        cycle_nodes: cycle_nodes,
    }
}

kahn_notebook : List(AnalyzedCell), List(Str) -> { order : List(Str), stalled : List(Str) }
kahn_notebook = |cells, done| {
    ready = List.fold(cells, [], |acc, c| {
        if List.any(done, |d| d == c.raw.id) {
            acc
        } else {
            all_met = List.all(c.all_deps, |dep| List.any(done, |d| d == dep))
            if all_met { List.append(acc, c.raw.id) } else { acc }
        }
    })
    if List.is_empty(ready) {
        remaining = List.fold(cells, [], |acc, c| {
            if List.any(done, |d| d == c.raw.id) { acc } else { List.append(acc, c.raw.id) }
        })
        { order: done, stalled: remaining }
    } else {
        kahn_notebook(cells, List.concat(done, ready))
    }
}

# Kahn's remainder includes downstream cells. A true member has a
# positive-length path back to itself along dependency edges.
dependency_reaches : List(AnalyzedCell), Str, List(Str), List(Str) -> Bool
dependency_reaches = |cells, start, pending, seen|
    match List.first(pending) {
        Err(_) => Bool.False
        Ok(cid) =>
            if cid == start {
                Bool.True
            } else {
                rest = List.drop_first(pending, 1)
                if List.any(seen, |id| id == cid) {
                    dependency_reaches(cells, start, rest, seen)
                } else {
                    deps = match List.find_first(cells, |c| c.raw.id == cid) {
                        Ok(c) => c.all_deps
                        Err(_) => []
                    }
                    dependency_reaches(cells, start, List.concat(deps, rest), List.append(seen, cid))
                }
            }
    }

execute_in_order : List(Str), List(AnalyzedCell), List(VarBinding), List(ExecRecord), U64 -> { env : List(VarBinding), records : List(ExecRecord) }
execute_in_order = |order, analyzed, env, recs, counter| {
    fin = List.fold(order, { env: env, records: recs, cnt: counter }, |st, cid| {
        next_cnt = st.cnt + 1
        match List.find_first(analyzed, |a| a.raw.id == cid) {
            Err(_) => { env: st.env, records: st.records, cnt: next_cnt }
            Ok(cell) => {
                outcome = eval_code_cell(cell.raw.id, cell.raw.source, st.env, next_cnt)
                {
                    env: outcome.env,
                    records: List.append(st.records, { id: cid, execution_count: next_cnt, outputs: outcome.outputs }),
                    cnt: next_cnt,
                }
            }
        }
    })
    { env: fin.env, records: fin.records }
}

# --- Variable Dependency Extraction ----------------------------------------

extract_cell_vars : Str -> { defines : List(Str), uses : List(Str) }
extract_cell_vars = |src| {
    if is_sandbox_forbidden(src) {
        { defines: [], uses: [] }
    } else {
        stmts = split_statements(src)
        List.fold(stmts, { defines: [], uses: [] }, |acc, stmt| {
            toks = tokenize_code(stmt)
            if List.is_empty(toks) {
                acc
            } else {
                is_assign = if List.len(toks) >= 2 {
                    match token_at(toks, 0) {
                        TIdent(_) => match token_at(toks, 1) {
                            TEq => Bool.True
                            _ => Bool.False
                        }
                        _ => Bool.False
                    }
                } else {
                    Bool.False
                }
                if is_assign {
                    lhs = match token_at(toks, 0) {
                        TIdent(name) => name
                        _ => ""
                    }
                    rhs_uses = collect_ident_uses(toks, 2, List.len(toks), acc.defines, acc.uses)
                    next_defs = if lhs != "" { add_unique_str(acc.defines, lhs) } else { acc.defines }
                    { defines: next_defs, uses: rhs_uses }
                } else {
                    expr_uses = collect_ident_uses(toks, 0, List.len(toks), acc.defines, acc.uses)
                    { defines: acc.defines, uses: expr_uses }
                }
            }
        })
    }
}

collect_ident_uses : List(Token), U64, U64, List(Str), List(Str) -> List(Str)
collect_ident_uses = |toks, idx, len, local_defs, acc| {
    if idx >= len {
        acc
    } else {
        match token_at(toks, idx) {
            TIdent(name) => {
                is_call = if idx + 1 < len {
                    match token_at(toks, idx + 1) {
                        TLParen => Bool.True
                        _ => Bool.False
                    }
                } else {
                    Bool.False
                }
                next_acc = if is_call or List.any(local_defs, |d| d == name) {
                    acc
                } else {
                    add_unique_str(acc, name)
                }
                collect_ident_uses(toks, idx + 1, len, local_defs, next_acc)
            }
            _ => collect_ident_uses(toks, idx + 1, len, local_defs, acc)
        }
    }
}

# --- Sandboxed Code Evaluator ----------------------------------------------

is_sandbox_forbidden : Str -> Bool
is_sandbox_forbidden = |src| {
    bytes = Str.to_utf8(src)
    clean = bytes_to_str(bytes)
    low = bytes_to_str(lowercase_bytes(bytes))
    Str.contains(clean, "__import__")
        or Str.contains(clean, "__builtins__")
        or Str.contains(clean, "__subclasses__")
        or Str.contains(clean, "__globals__")
        or Str.contains(low, "import ")
        or Str.contains(low, "import\t")
        or low == "import"
        or Str.contains(low, "from ")
        or Str.contains(low, "os.")
        or Str.contains(low, "sys.")
        or Str.contains(low, "open(")
        or Str.contains(low, "subprocess")
        or Str.contains(low, "socket")
        or Str.contains(low, "eval(")
        or Str.contains(low, "exec(")
        or Str.contains(low, "compile(")
}

eval_code_cell : Str, Str, List(VarBinding), U64 -> { env : List(VarBinding), outputs : List(CellOutput) }
eval_code_cell = |cid, src, env, exec_cnt| {
    if is_sandbox_forbidden(src) {
        {
            env: env,
            outputs: [
                ErrOutput({
                    ename: "SandboxError",
                    evalue: "ambient capability forbidden in sandbox",
                    traceback: [
                        "Traceback (most recent call last):",
                        "  Cell ${cid}: ${src}",
                        "SandboxError: ambient capability forbidden in sandbox",
                    ],
                }),
            ],
        }
    } else {
        stmts = split_statements(src)
        eval_stmts(cid, src, stmts, 0, List.len(stmts), env, env, VText(""), Bool.False, exec_cnt)
    }
}

eval_stmts : Str, Str, List(Str), U64, U64, List(VarBinding), List(VarBinding), NbVal, Bool, U64 -> { env : List(VarBinding), outputs : List(CellOutput) }
eval_stmts = |cid, src, stmts, idx, len, orig_env, cur_env, last_val, has_val, exec_cnt| {
    if idx >= len {
        outs = if has_val {
            [ExecResult({ execution_count: exec_cnt, text_plain: nb_val_to_str(last_val) })]
        } else {
            []
        }
        { env: cur_env, outputs: outs }
    } else {
        stmt = trim_spaces_str(List.get(stmts, idx) ?? "")
        if stmt == "" or Str.starts_with(stmt, "#") {
            eval_stmts(cid, src, stmts, idx + 1, len, orig_env, cur_env, last_val, has_val, exec_cnt)
        } else {
            toks = tokenize_code(stmt)
            if List.any(toks, is_invalid_tok) {
                {
                    env: orig_env,
                    outputs: [make_err_out(cid, src, "SyntaxError", "invalid syntax")],
                }
            } else {
                is_assign = if List.len(toks) >= 2 {
                    match token_at(toks, 0) {
                        TIdent(_) => match token_at(toks, 1) {
                            TEq => Bool.True
                            _ => Bool.False
                        }
                        _ => Bool.False
                    }
                } else {
                    Bool.False
                }
                if is_assign {
                    lhs = match token_at(toks, 0) {
                        TIdent(name) => name
                        _ => ""
                    }
                    match parse_expr(toks, 2, cur_env, 0) {
                        Err(EvalErr(e)) => {
                            env: orig_env,
                            outputs: [make_err_out(cid, src, e.ename, e.evalue)],
                        }
                        Ok(res) =>
                            if res.next != List.len(toks) {
                                {
                                    env: orig_env,
                                    outputs: [make_err_out(cid, src, "SyntaxError", "unexpected trailing tokens")],
                                }
                            } else {
                                next_env = bind_var(cur_env, lhs, res.val)
                                eval_stmts(cid, src, stmts, idx + 1, len, orig_env, next_env, res.val, Bool.True, exec_cnt)
                            }
                    }
                } else {
                    match parse_expr(toks, 0, cur_env, 0) {
                        Err(EvalErr(e)) => {
                            env: orig_env,
                            outputs: [make_err_out(cid, src, e.ename, e.evalue)],
                        }
                        Ok(res) =>
                            if res.next != List.len(toks) {
                                {
                                    env: orig_env,
                                    outputs: [make_err_out(cid, src, "SyntaxError", "unexpected trailing tokens")],
                                }
                            } else {
                                eval_stmts(cid, src, stmts, idx + 1, len, orig_env, cur_env, res.val, Bool.True, exec_cnt)
                            }
                    }
                }
            }
        }
    }
}

make_err_out : Str, Str, Str, Str -> CellOutput
make_err_out = |cid, src, ename, evalue| {
    ErrOutput({
        ename: ename,
        evalue: evalue,
        traceback: [
            "Traceback (most recent call last):",
            "  Cell ${cid}: ${src}",
            "${ename}: ${evalue}",
        ],
    })
}

bind_var : List(VarBinding), Str, NbVal -> List(VarBinding)
bind_var = |env, name, val| {
    if List.any(env, |b| b.name == name) {
        List.map(env, |b| if b.name == name { { name: name, val: val } } else { b })
    } else {
        List.append(env, { name: name, val: val })
    }
}

lookup_var : List(VarBinding), Str -> Try(NbVal, [NotFound])
lookup_var = |env, name| match List.find_first(env, |b| b.name == name) {
    Ok(b) => Ok(b.val)
    Err(_) => Err(NotFound)
}

# --- Tokenizer & Recursive Descent Parser ----------------------------------

tokenize_code : Str -> List(Token)
tokenize_code = |s| {
    bytes = Str.to_utf8(s)
    tok_loop(bytes, 0, List.len(bytes), [])
}

tok_loop : List(U8), U64, U64, List(Token) -> List(Token)
tok_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            tok_loop(bytes, idx + 1, len, acc)
        } else if b == 35 {
            # `#` comment to end of statement
            acc
        } else if b == 43 {
            tok_loop(bytes, idx + 1, len, List.append(acc, TPlus))
        } else if b == 45 {
            tok_loop(bytes, idx + 1, len, List.append(acc, TMinus))
        } else if b == 42 {
            tok_loop(bytes, idx + 1, len, List.append(acc, TStar))
        } else if b == 47 {
            tok_loop(bytes, idx + 1, len, List.append(acc, TSlash))
        } else if b == 37 {
            tok_loop(bytes, idx + 1, len, List.append(acc, TPercent))
        } else if b == 40 {
            tok_loop(bytes, idx + 1, len, List.append(acc, TLParen))
        } else if b == 41 {
            tok_loop(bytes, idx + 1, len, List.append(acc, TRParen))
        } else if b == 91 {
            tok_loop(bytes, idx + 1, len, List.append(acc, TLBracket))
        } else if b == 93 {
            tok_loop(bytes, idx + 1, len, List.append(acc, TRBracket))
        } else if b == 44 {
            tok_loop(bytes, idx + 1, len, List.append(acc, TComma))
        } else if b == 61 {
            tok_loop(bytes, idx + 1, len, List.append(acc, TEq))
        } else if b == 34 or b == 39 {
            scanned = scan_str(bytes, idx + 1, len, b, [])
            if scanned.ok {
                tok_loop(bytes, scanned.next, len, List.append(acc, TStr(scanned.text)))
            } else {
                List.append(acc, TInvalid)
            }
        } else if is_digit(b) {
            end_i = scan_num(bytes, idx, len)
            match parse_fp_bytes(bytes, idx, end_i) {
                Ok(n) => tok_loop(bytes, end_i, len, List.append(acc, TNum(n)))
                Err(_) => List.append(acc, TInvalid)
            }
        } else if is_ident_start(b) {
            end_i = scan_ident(bytes, idx, len)
            ident = bytes_to_str(List.sublist(bytes, { start: idx, len: end_i - idx }))
            tok_loop(bytes, end_i, len, List.append(acc, TIdent(ident)))
        } else {
            List.append(acc, TInvalid)
        }
    }
}

scan_str : List(U8), U64, U64, U8, List(U8) -> { ok : Bool, text : Str, next : U64 }
scan_str = |bytes, idx, len, quote, acc| {
    if idx >= len {
        { ok: Bool.False, text: "", next: len }
    } else {
        b = byte_at(bytes, idx)
        if b == quote {
            { ok: Bool.True, text: bytes_to_str(acc), next: idx + 1 }
        } else if b == 92 and idx + 1 < len {
            scan_str(bytes, idx + 2, len, quote, List.append(acc, byte_at(bytes, idx + 1)))
        } else {
            scan_str(bytes, idx + 1, len, quote, List.append(acc, b))
        }
    }
}

scan_num : List(U8), U64, U64 -> U64
scan_num = |bytes, idx, len| {
    i1 = scan_digits(bytes, idx, len)
    if i1 < len and byte_at(bytes, i1) == 46 { scan_digits(bytes, i1 + 1, len) } else { i1 }
}

scan_digits : List(U8), U64, U64 -> U64
scan_digits = |bytes, idx, len|
    if idx < len and is_digit(byte_at(bytes, idx)) { scan_digits(bytes, idx + 1, len) } else { idx }

scan_ident : List(U8), U64, U64 -> U64
scan_ident = |bytes, idx, len|
    if idx < len and is_ident_char(byte_at(bytes, idx)) { scan_ident(bytes, idx + 1, len) } else { idx }

is_invalid_tok : Token -> Bool
is_invalid_tok = |t| match t {
    TInvalid => Bool.True
    _ => Bool.False
}

parse_expr : List(Token), U64, List(VarBinding), U64 -> EvalRes
parse_expr = |toks, idx, env, depth| {
    if depth > 48 {
        Err(EvalErr({ ename: "SyntaxError", evalue: "expression too deep" }))
    } else {
        parse_add(toks, idx, env, depth + 1)
    }
}

parse_add : List(Token), U64, List(VarBinding), U64 -> EvalRes
parse_add = |toks, idx, env, depth| {
    match parse_mul(toks, idx, env, depth) {
        Err(e) => Err(e)
        Ok(lhs) => parse_add_tail(toks, lhs.next, lhs.val, env, depth)
    }
}

parse_add_tail : List(Token), U64, NbVal, List(VarBinding), U64 -> EvalRes
parse_add_tail = |toks, idx, acc, env, depth| {
    if idx >= List.len(toks) {
        Ok({ val: acc, next: idx })
    } else {
        match token_at(toks, idx) {
            TPlus => match parse_mul(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 0) {
                    Ok(v) => parse_add_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            TMinus => match parse_mul(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 1) {
                    Ok(v) => parse_add_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            _ => Ok({ val: acc, next: idx })
        }
    }
}

parse_mul : List(Token), U64, List(VarBinding), U64 -> EvalRes
parse_mul = |toks, idx, env, depth| {
    match parse_unary(toks, idx, env, depth) {
        Err(e) => Err(e)
        Ok(lhs) => parse_mul_tail(toks, lhs.next, lhs.val, env, depth)
    }
}

parse_mul_tail : List(Token), U64, NbVal, List(VarBinding), U64 -> EvalRes
parse_mul_tail = |toks, idx, acc, env, depth| {
    if idx >= List.len(toks) {
        Ok({ val: acc, next: idx })
    } else {
        match token_at(toks, idx) {
            TStar => match parse_unary(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 2) {
                    Ok(v) => parse_mul_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            TSlash => match parse_unary(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 3) {
                    Ok(v) => parse_mul_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            TPercent => match parse_unary(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(rhs) => match apply_binop(acc, rhs.val, 4) {
                    Ok(v) => parse_mul_tail(toks, rhs.next, v, env, depth)
                    Err(e) => Err(e)
                }
            }
            _ => Ok({ val: acc, next: idx })
        }
    }
}

parse_unary : List(Token), U64, List(VarBinding), U64 -> EvalRes
parse_unary = |toks, idx, env, depth| {
    if idx >= List.len(toks) {
        Err(EvalErr({ ename: "SyntaxError", evalue: "unexpected end of expression" }))
    } else {
        match token_at(toks, idx) {
            TMinus => match parse_unary(toks, idx + 1, env, depth) {
                Err(e) => Err(e)
                Ok(res) => match res.val {
                    VNum(n) => Ok({ val: VNum(0 - n), next: res.next })
                    _ => Err(EvalErr({ ename: "TypeError", evalue: "bad operand type for unary -" }))
                }
            }
            TPlus => parse_unary(toks, idx + 1, env, depth)
            _ => parse_primary(toks, idx, env, depth)
        }
    }
}

parse_primary : List(Token), U64, List(VarBinding), U64 -> EvalRes
parse_primary = |toks, idx, env, depth| {
    if idx >= List.len(toks) {
        Err(EvalErr({ ename: "SyntaxError", evalue: "unexpected end of expression" }))
    } else {
        match token_at(toks, idx) {
            TNum(n) => Ok({ val: VNum(n), next: idx + 1 })
            TStr(s) => Ok({ val: VText(s), next: idx + 1 })
            TLParen => match parse_expr(toks, idx + 1, env, depth + 1) {
                Err(e) => Err(e)
                Ok(inner) =>
                    if inner.next < List.len(toks) {
                        match token_at(toks, inner.next) {
                            TRParen => Ok({ val: inner.val, next: inner.next + 1 })
                            _ => Err(EvalErr({ ename: "SyntaxError", evalue: "expected closing ')'" }))
                        }
                    } else {
                        Err(EvalErr({ ename: "SyntaxError", evalue: "expected closing ')'" }))
                    }
            }
            TLBracket => parse_list_lit(toks, idx + 1, env, depth + 1, [])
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
                    match lookup_var(env, name) {
                        Ok(v) => Ok({ val: v, next: idx + 1 })
                        Err(_) => Err(EvalErr({ ename: "NameError", evalue: "name '${name}' is not defined" }))
                    }
                }
            }
            _ => Err(EvalErr({ ename: "SyntaxError", evalue: "invalid syntax" }))
        }
    }
}

parse_list_lit : List(Token), U64, List(VarBinding), U64, List(I64) -> EvalRes
parse_list_lit = |toks, idx, env, depth, acc| {
    if idx >= List.len(toks) {
        Err(EvalErr({ ename: "SyntaxError", evalue: "unclosed list literal" }))
    } else {
        match token_at(toks, idx) {
            TRBracket => Ok({ val: VList(acc), next: idx + 1 })
            _ => match parse_expr(toks, idx, env, depth) {
                Err(e) => Err(e)
                Ok(elt) => match elt.val {
                    VNum(n) => {
                        next_acc = List.append(acc, n)
                        if elt.next >= List.len(toks) {
                            Err(EvalErr({ ename: "SyntaxError", evalue: "unclosed list literal" }))
                        } else {
                            match token_at(toks, elt.next) {
                                TRBracket => Ok({ val: VList(next_acc), next: elt.next + 1 })
                                TComma => parse_list_lit(toks, elt.next + 1, env, depth, next_acc)
                                _ => Err(EvalErr({ ename: "SyntaxError", evalue: "expected ',' or ']'" }))
                            }
                        }
                    }
                    _ => Err(EvalErr({ ename: "TypeError", evalue: "list elements must be numeric" }))
                }
            }
        }
    }
}

parse_call : Str, List(Token), U64, List(VarBinding), U64 -> EvalRes
parse_call = |fname, toks, idx, env, depth| {
    match parse_args(toks, idx, env, depth, []) {
        Err(e) => Err(e)
        Ok(res) => match eval_builtin(lower_ascii(fname), res.args) {
            Ok(v) => Ok({ val: v, next: res.next })
            Err(e) => Err(e)
        }
    }
}

parse_args : List(Token), U64, List(VarBinding), U64, List(NbVal) -> Try({ args : List(NbVal), next : U64 }, [EvalErr({ ename : Str, evalue : Str })])
parse_args = |toks, idx, env, depth, acc| {
    if idx >= List.len(toks) {
        Err(EvalErr({ ename: "SyntaxError", evalue: "unclosed call" }))
    } else {
        match token_at(toks, idx) {
            TRParen => Ok({ args: acc, next: idx + 1 })
            _ => match parse_expr(toks, idx, env, depth) {
                Err(e) => Err(e)
                Ok(elt) => {
                    next_acc = List.append(acc, elt.val)
                    if elt.next >= List.len(toks) {
                        Err(EvalErr({ ename: "SyntaxError", evalue: "unclosed call" }))
                    } else {
                        match token_at(toks, elt.next) {
                            TRParen => Ok({ args: next_acc, next: elt.next + 1 })
                            TComma => parse_args(toks, elt.next + 1, env, depth, next_acc)
                            _ => Err(EvalErr({ ename: "SyntaxError", evalue: "expected ',' or ')'" }))
                        }
                    }
                }
            }
        }
    }
}

eval_builtin : Str, List(NbVal) -> Try(NbVal, [EvalErr({ ename : Str, evalue : Str })])
eval_builtin = |name, args| {
    match name {
        "sum" => {
            nums = flatten_nb_nums(args)
            Ok(VNum(List.fold(nums, 0, |a, b| a + b)))
        }
        "min" => {
            nums = flatten_nb_nums(args)
            match List.get(nums, 0) {
                Err(_) => Ok(VNum(0))
                Ok(f) => Ok(VNum(List.fold(nums, f, |a, b| if b < a { b } else { a })))
            }
        }
        "max" => {
            nums = flatten_nb_nums(args)
            match List.get(nums, 0) {
                Err(_) => Ok(VNum(0))
                Ok(f) => Ok(VNum(List.fold(nums, f, |a, b| if b > a { b } else { a })))
            }
        }
        "round" => {
            match List.get(args, 0) {
                Ok(VNum(x)) => {
                    nd = match List.get(args, 1) {
                        Ok(VNum(d)) => d / fp_scale
                        _ => 0
                    }
                    Ok(VNum(round_fp(x, nd)))
                }
                _ => Err(EvalErr({ ename: "TypeError", evalue: "round() requires numeric argument" }))
            }
        }
        "abs" => match List.get(args, 0) {
            Ok(VNum(x)) => Ok(VNum(if x < 0 { 0 - x } else { x }))
            _ => Err(EvalErr({ ename: "TypeError", evalue: "abs() requires numeric argument" }))
        }
        "len" => match List.get(args, 0) {
            Ok(VList(xs)) => Ok(VNum(List.len(xs).to_i64_wrap() * fp_scale))
            Ok(VText(s)) => Ok(VNum(List.len(Str.to_utf8(s)).to_i64_wrap() * fp_scale))
            _ => Err(EvalErr({ ename: "TypeError", evalue: "len() unsupported operand" }))
        }
        _ => Err(EvalErr({ ename: "NameError", evalue: "unknown function '${name}'" }))
    }
}

flatten_nb_nums : List(NbVal) -> List(I64)
flatten_nb_nums = |args| {
    List.fold(args, [], |acc, a| match a {
        VNum(n) => List.append(acc, n)
        VList(xs) => List.concat(acc, xs)
        VText(_) => acc
    })
}

# --- Fixed-Point Arithmetic ------------------------------------------------

apply_binop : NbVal, NbVal, U8 -> Try(NbVal, [EvalErr({ ename : Str, evalue : Str })])
apply_binop = |lhs, rhs, op| {
    match lhs {
        VNum(a) => match rhs {
            VNum(b) =>
                if op == 0 {
                    Ok(VNum(a + b))
                } else if op == 1 {
                    Ok(VNum(a - b))
                } else if op == 2 {
                    Ok(VNum(mul_fp(a, b)))
                } else if op == 3 {
                    if b == 0 {
                        Err(EvalErr({ ename: "ZeroDivisionError", evalue: "division by zero" }))
                    } else {
                        Ok(VNum(div_fp(a, b)))
                    }
                } else {
                    if b == 0 {
                        Err(EvalErr({ ename: "ZeroDivisionError", evalue: "integer modulo by zero" }))
                    } else {
                        aa = if a < 0 { 0 - a } else { a }
                        bb = if b < 0 { 0 - b } else { b }
                        rem = aa % bb
                        Ok(VNum(if a < 0 { 0 - rem } else { rem }))
                    }
                }
            _ => Err(EvalErr({ ename: "TypeError", evalue: "unsupported operand type" }))
        }
        VText(s1) => match rhs {
            VText(s2) => if op == 0 { Ok(VText("${s1}${s2}")) } else { Err(EvalErr({ ename: "TypeError", evalue: "unsupported string op" })) }
            _ => Err(EvalErr({ ename: "TypeError", evalue: "unsupported operand type" }))
        }
        _ => Err(EvalErr({ ename: "TypeError", evalue: "unsupported operand type" }))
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

div_fp : I64, I64 -> I64
div_fp = |a, b| {
    neg = (a < 0) != (b < 0)
    aa = if a < 0 { 0 - a } else { a }
    bb = if b < 0 { 0 - b } else { b }
    whole = aa / bb
    rem0 = aa % bb
    frac = div_frac_digits(rem0, bb, 6, 0)
    mag = whole * fp_scale + frac
    if neg { 0 - mag } else { mag }
}

div_frac_digits : I64, I64, U64, I64 -> I64
div_frac_digits = |rem, denom, left, acc| {
    if left == 0 {
        if rem * 2 >= denom { acc + 1 } else { acc }
    } else {
        scaled = rem * 10
        div_frac_digits(scaled % denom, denom, left - 1, acc * 10 + (scaled / denom))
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
        if idx0 >= end_i { Err(BadNum) } else { parse_fp_whole(bytes, idx0, end_i, 0, Bool.False, neg) }
    }
}

parse_fp_whole : List(U8), U64, U64, I64, Bool, Bool -> Try(I64, [BadNum])
parse_fp_whole = |bytes, idx, end_i, whole, saw, neg| {
    if idx >= end_i {
        if saw { Ok(if neg { 0 - whole * fp_scale } else { whole * fp_scale }) } else { Err(BadNum) }
    } else {
        b = byte_at(bytes, idx)
        if is_digit(b) {
            parse_fp_whole(bytes, idx + 1, end_i, whole * 10 + (b - 48).to_i64(), Bool.True, neg)
        } else if b == 46 {
            parse_fp_frac(bytes, idx + 1, end_i, whole, 0, 0, saw, neg)
        } else {
            Err(BadNum)
        }
    }
}

parse_fp_frac : List(U8), U64, U64, I64, I64, U64, Bool, Bool -> Try(I64, [BadNum])
parse_fp_frac = |bytes, idx, end_i, whole, frac, digits, saw, neg| {
    if idx >= end_i {
        if saw or digits > 0 {
            mag = whole * fp_scale + pad_frac(frac, digits)
            Ok(if neg { 0 - mag } else { mag })
        } else {
            Err(BadNum)
        }
    } else {
        b = byte_at(bytes, idx)
        if is_digit(b) {
            nf = if digits < 6 { frac * 10 + (b - 48).to_i64() } else { frac }
            nd = if digits < 6 { digits + 1 } else { digits }
            parse_fp_frac(bytes, idx + 1, end_i, whole, nf, nd, Bool.True, neg)
        } else {
            Err(BadNum)
        }
    }
}

pad_frac : I64, U64 -> I64
pad_frac = |frac, digits| if digits >= 6 { frac } else { pad_frac(frac * 10, digits + 1) }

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
    if len >= 6 { bytes_to_str(bytes) } else { bytes_to_str(List.concat(List.repeat(48.U8, 6 - len), bytes)) }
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

nb_val_to_str : NbVal -> Str
nb_val_to_str = |v| match v {
    VNum(n) => format_fp(n)
    VText(s) => s
    VList(xs) => "[${Str.join_with(List.map(xs, format_fp), ", ")}]"
}

# --- Exports (.ipynb v4, .html, .roc) --------------------------------------

export_ipynb : Model -> Str
export_ipynb = |model| {
    cells_j = List.map(model.cells, encode_ipynb_cell)
    encode_json_safe(
        RocJson.Object([
            { key: "nbformat", value: RocJson.Number("4") },
            { key: "nbformat_minor", value: RocJson.Number("5") },
            {
                key: "metadata",
                value: RocJson.Object([
                    {
                        key: "kernelspec",
                        value: RocJson.Object([
                            { key: "name", value: RocJson.String("roclet") },
                            { key: "display_name", value: RocJson.String("Roclet") },
                            { key: "language", value: RocJson.String("python") },
                        ]),
                    },
                    { key: "mode", value: RocJson.String(model.mode) },
                ]),
            },
            { key: "cells", value: RocJson.Array(cells_j) },
        ]),
    )
}

encode_ipynb_cell : NbCell -> RocJson
encode_ipynb_cell = |c| {
    src_lines = List.map(split_lines_str(c.source), |s| RocJson.String(s))
    base = [
        { key: "id", value: RocJson.String(c.id) },
        { key: "cell_type", value: RocJson.String(c.cell_type) },
        { key: "metadata", value: RocJson.Object([]) },
        { key: "source", value: RocJson.Array(src_lines) },
    ]
    if c.cell_type == "code" {
        ec_val = if c.execution_count == 0 { RocJson.Null } else { RocJson.Number(U64.to_str(c.execution_count)) }
        outs = List.map(c.outputs, encode_output_json)
        RocJson.Object(
            List.concat(
                base,
                [
                    { key: "execution_count", value: ec_val },
                    { key: "outputs", value: RocJson.Array(outs) },
                ],
            ),
        )
    } else {
        RocJson.Object(base)
    }
}

encode_output_json : CellOutput -> RocJson
encode_output_json = |o| match o {
    ExecResult(r) =>
        RocJson.Object([
            { key: "output_type", value: RocJson.String("execute_result") },
            { key: "execution_count", value: RocJson.Number(U64.to_str(r.execution_count)) },
            {
                key: "data",
                value: RocJson.Object([{ key: "text/plain", value: RocJson.String(r.text_plain) }]),
            },
            { key: "metadata", value: RocJson.Object([]) },
        ])
    ErrOutput(e) =>
        RocJson.Object([
            { key: "output_type", value: RocJson.String("error") },
            { key: "ename", value: RocJson.String(e.ename) },
            { key: "evalue", value: RocJson.String(e.evalue) },
            { key: "traceback", value: RocJson.Array(List.map(e.traceback, |s| RocJson.String(s))) },
        ])
}

export_html : Model -> Str
export_html = |model| {
    sections = List.map(model.cells, |c| {
        if c.cell_type == "markdown" {
            "<section class=\"cell-md\" data-id=\"${escape_html(c.id)}\"><p>${escape_html(c.source)}</p></section>"
        } else {
            out_s = Str.join_with(List.map(c.outputs, format_output_plain), " | ")
            "<section class=\"cell-code\" data-id=\"${escape_html(c.id)}\"><pre><code>${escape_html(c.source)}</code></pre><output>${escape_html(out_s)}</output></section>"
        }
    })
    body = Str.join_with(sections, "")
    "<!doctype html><html><head><meta charset=\"utf-8\"><title>Notebook (${escape_html(model.mode)})</title></head><body><main>${body}</main></body></html>"
}

export_roc : Model -> Str
export_roc = |model| {
    header = [
        "app [main] { pf: platform \"roc-stdio\" }",
        "",
        "# Exported from Notebook (mode=${model.mode})",
    ]
    body_lines = List.fold(model.cells, [], |acc, c| {
        if c.cell_type == "markdown" {
            List.append(acc, "# [md:${c.id}] ${c.source}")
        } else {
            out_s = Str.join_with(List.map(c.outputs, format_output_plain), "; ")
            List.concat(acc, ["# [code:${c.id}] ${c.source}", "# => ${out_s}"])
        }
    })
    footer = [
        "main = \"notebook:${model.mode}:cells=${U64.to_str(List.len(model.cells))}\"",
    ]
    Str.join_with(List.concat(List.concat(header, body_lines), footer), "\n")
}

format_output_plain : CellOutput -> Str
format_output_plain = |o| match o {
    ExecResult(r) => r.text_plain
    ErrOutput(e) => "${e.ename}: ${e.evalue}"
}

escape_html : Str -> Str
escape_html = |s| {
    bytes = Str.to_utf8(s)
    escaped = List.fold(bytes, [], |acc, b| {
        if b == 38 {
            List.concat(acc, Str.to_utf8("&amp;"))
        } else if b == 60 {
            List.concat(acc, Str.to_utf8("&lt;"))
        } else if b == 62 {
            List.concat(acc, Str.to_utf8("&gt;"))
        } else if b == 34 {
            List.concat(acc, Str.to_utf8("&quot;"))
        } else {
            List.append(acc, b)
        }
    })
    bytes_to_str(escaped)
}

# --- Semantic UI View, Layout, Stdio View ----------------------------------

view : Model -> Str
view = |model| layout(model, 120, 40)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    cell_nodes = List.map(model.cells, |c| {
        if c.cell_type == "markdown" {
            Ui.card("Markdown [${c.id}]", [Ui.text(c.source)])
        } else {
            ec_s = if c.execution_count == 0 { " " } else { U64.to_str(c.execution_count) }
            out_s = if List.is_empty(c.outputs) {
                "(no output)"
            } else {
                Str.join_with(List.map(c.outputs, format_output_plain), " | ")
            }
            Ui.card("In [${ec_s}] ${c.id}", [
                Ui.text(c.source),
                Ui.note("Out [${ec_s}]: ${out_s}"),
            ])
        }
    })
    cyc_alert = if model.cycle_detected {
        [Ui.alert("error", "Cycle detected: ${Str.join_with(model.cycle_nodes, ", ")}")]
    } else {
        []
    }
    status = Ui.status_bar_text(
        "Notebook",
        "mode=${model.mode} cells=${U64.to_str(List.len(model.cells))} order=${Str.join_with(model.execution_order, ",")} vp=${U64.to_str(width)}x${U64.to_str(height)} | ${model.last_reply}",
    )
    doc = Ui.doc(
        "Notebook (.ipynb v4 + Roclet)",
        Ui.document([
            Ui.page(
                "Notebook",
                List.concat(
                    [Ui.heading(1, "Notebook (${model.mode})")],
                    List.concat(cyc_alert, List.concat(cell_nodes, [status])),
                ),
            ),
        ]),
        [
            Ui.action("run", "run", "Run All"),
            Ui.action("ipynb", "export ipynb", "Export .ipynb"),
            Ui.action("html", "export html", "Export .html"),
            Ui.action("roc", "export roc", "Export .roc"),
        ],
    )
    Ui.render_json(doc)
}

stdio_view : Model -> Str
stdio_view = |model|
    if Str.starts_with(model.last_reply, "id.notebook/v1:") {
        model.last_reply
    } else {
        Line.format_lines(model.stdio_lines)
    }

# --- Records, Snapshot, Restore (RocJson.encode) ---------------------------

records : Model -> Str
records = |model| {
    cells_j = List.map(model.cells, |c| {
        ec_val = if c.execution_count == 0 { RocJson.Null } else { RocJson.Number(U64.to_str(c.execution_count)) }
        RocJson.Object([
            { key: "id", value: RocJson.String(c.id) },
            { key: "cell_type", value: RocJson.String(c.cell_type) },
            { key: "source", value: RocJson.String(c.source) },
            { key: "deps", value: RocJson.Array(List.map(c.deps, |s| RocJson.String(s))) },
            { key: "auto_deps", value: RocJson.Array(List.map(c.auto_deps, |s| RocJson.String(s))) },
            { key: "execution_count", value: ec_val },
            { key: "outputs", value: RocJson.Array(List.map(c.outputs, encode_output_json)) },
        ])
    })
    encode_json_safe(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("notebook") },
            { key: "nbformat", value: RocJson.Number("4") },
            { key: "nbformat_minor", value: RocJson.Number("5") },
            { key: "mode", value: RocJson.String(model.mode) },
            { key: "execution_order", value: RocJson.Array(List.map(model.execution_order, |s| RocJson.String(s))) },
            { key: "cycle_detected", value: RocJson.Bool(model.cycle_detected) },
            { key: "cycle_nodes", value: RocJson.Array(List.map(model.cycle_nodes, |s| RocJson.String(s))) },
            { key: "cells", value: RocJson.Array(cells_j) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_reply", value: RocJson.String(model.last_reply) },
            { key: "graph_records", value: RocJson.String(graph_records_of(model)) },
        ]),
    )
}

## Emit newline-delimited ID-graph triples (subject<TAB>predicate<TAB>json_object)
## under id.notebook/v1 for every cell and explicit/automatic dependency edge.
graph_records_of : Model -> Str
graph_records_of = |model| {
    lines = List.fold(model.cells, [], |acc, c| {
        subject = "id.notebook/v1:cell:${encode_id_component(c.id)}"
        base = [
            triple_line(subject, "type", Line.json_quote("notebook_cell")),
            triple_line(subject, "id", Line.json_quote(c.id)),
            triple_line(subject, "cell_type", Line.json_quote(c.cell_type)),
            triple_line(subject, "mode", Line.json_quote(model.mode)),
            triple_line(subject, "execution_count", U64.to_str(c.execution_count)),
            triple_line(subject, "source", Line.json_quote(c.source)),
        ]
        all_deps = add_unique_strs(c.deps, c.auto_deps)
        dep_lines = List.map(all_deps, |d| triple_line(subject, "depends_on", Line.json_quote(d)))
        List.concat(acc, List.concat(base, dep_lines))
    })
    Str.join_with(lines, "\n")
}

triple_line : Str, Str, Str -> Str
triple_line = |subject, predicate, obj| "${subject}\t${predicate}\t${obj}"

encode_id_component : Str -> Str
encode_id_component = |text| {
    encoded = List.fold(Str.to_utf8(text), [], |out, b| {
        is_unreserved =
            (b >= 65 and b <= 90) or
            (b >= 97 and b <= 122) or
            (b >= 48 and b <= 57) or
            b == 45 or b == 95 or b == 46
        if is_unreserved {
            List.append(out, b)
        } else {
            List.concat(out, [37, hex_upper(b / 16), hex_upper(b % 16)])
        }
    })
    bytes_to_str(encoded)
}

hex_upper : U8 -> U8
hex_upper = |n| if n < 10 { 48 + n } else { 55 + n }

snapshot : Model -> Str
snapshot = |model| {
    cells_j = List.map(model.cells, |c| {
        RocJson.Object([
            { key: "id", value: RocJson.String(c.id) },
            { key: "cell_type", value: RocJson.String(c.cell_type) },
            { key: "source", value: RocJson.String(c.source) },
            { key: "deps", value: RocJson.Array(List.map(c.deps, |s| RocJson.String(s))) },
        ])
    })
    encode_json_safe(
        RocJson.Object([
            { key: "v", value: RocJson.String("NB1") },
            { key: "mode", value: RocJson.String(model.mode) },
            { key: "cells", value: RocJson.Array(cells_j) },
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
            if json_str_or(doc, "v", "") != "NB1" {
                init(0)
            } else {
                mode_raw = lower_ascii(json_str_or(doc, "mode", "roclet"))
                mode = if mode_raw == "ipynb" { "ipynb" } else { "roclet" }
                raws = parse_ipynb_cells(json_arr_or(doc, "cells"), 0, List.len(json_arr_or(doc, "cells")), [])
                executed = run_notebook(mode, raws)
                reply = json_str_or(doc, "last_reply", "RESTORED")
                lines = List.map(json_arr_or(doc, "stdio_lines"), |it| match RocJson.as_string(it) {
                    Ok(s) => s
                    Err(_) => ""
                })
                stdio_lines = if List.is_empty(lines) { [reply] } else { lines }
                {
                    mode: mode,
                    cells: executed.cells,
                    execution_order: executed.order,
                    cycle_detected: executed.cycle_detected,
                    cycle_nodes: executed.cycle_nodes,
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

split_statements : Str -> List(Str)
split_statements = |s| {
    bytes = Str.to_utf8(s)
    split_stmt_loop(bytes, 0, List.len(bytes), 0, [], [])
}

split_stmt_loop : List(U8), U64, U64, U8, List(U8), List(Str) -> List(Str)
split_stmt_loop = |bytes, idx, len, in_quote, cur, acc| {
    if idx >= len {
        if List.is_empty(cur) { acc } else { List.append(acc, bytes_to_str(cur)) }
    } else {
        b = byte_at(bytes, idx)
        if in_quote != 0 {
            next_q = if b == in_quote { 0.U8 } else { in_quote }
            split_stmt_loop(bytes, idx + 1, len, next_q, List.append(cur, b), acc)
        } else if b == 34 or b == 39 {
            split_stmt_loop(bytes, idx + 1, len, b, List.append(cur, b), acc)
        } else if b == 59 or b == 10 {
            next_acc = if List.is_empty(cur) { acc } else { List.append(acc, bytes_to_str(cur)) }
            split_stmt_loop(bytes, idx + 1, len, 0, [], next_acc)
        } else {
            split_stmt_loop(bytes, idx + 1, len, 0, List.append(cur, b), acc)
        }
    }
}

split_lines_str : Str -> List(Str)
split_lines_str = |s| {
    parts = Line.split_newlines_bytes(Str.to_utf8(s))
    List.map(parts, bytes_to_str)
}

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

lower_byte : U8 -> U8
lower_byte = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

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

find_cell : List(NbCell), Str -> Try(NbCell, [NotFound])
find_cell = |cells, cid| match List.find_first(cells, |c| c.id == cid) {
    Ok(c) => Ok(c)
    Err(_) => Err(NotFound)
}

first_plain_output : List(NbCell), Str -> Str
first_plain_output = |cells, cid| match find_cell(cells, cid) {
    Ok(c) => match List.get(c.outputs, 0) {
        Ok(ExecResult(r)) => r.text_plain
        _ => ""
    }
    Err(_) => ""
}

first_err_name : List(NbCell), Str -> Str
first_err_name = |cells, cid| match find_cell(cells, cid) {
    Ok(c) => match List.get(c.outputs, 0) {
        Ok(ErrOutput(e)) => e.ename
        _ => ""
    }
    Err(_) => ""
}

expect {
    # Out-of-order Roclet DAG execution via automatic variable dependency detection
    m0 = init(0)
    c_base_ec = match find_cell(m0.cells, "c_base") {
        Ok(c) => c.execution_count
        Err(_) => 0
    }
    c_derived_ec = match find_cell(m0.cells, "c_derived") {
        Ok(c) => c.execution_count
        Err(_) => 0
    }
    m0.execution_order == ["c_base", "c_derived"]
        and c_base_ec == 1
        and c_derived_ec == 2
        and first_plain_output(m0.cells, "c_derived") == "42"
        and !m0.cycle_detected
}

expect {
    # ZeroDivisionError and SandboxError isolated from healthy sibling cells
    m0 = update(init(0), 1, "clear")
    m1 = update(m0, 1, "mode ipynb")
    m2 = update(m1, 1, "add_code healthy1 x = 10")
    m3 = update(m2, 1, "add_code failing 1 / 0")
    m4 = update(m3, 1, "add_code sandbox_bad import os; open(\"/etc/passwd\")")
    m5 = update(m4, 1, "add_code healthy2 y = x + 5")
    m6 = update(m5, 1, "run")
    first_err_name(m6.cells, "failing") == "ZeroDivisionError"
        and first_err_name(m6.cells, "sandbox_bad") == "SandboxError"
        and first_plain_output(m6.cells, "healthy2") == "15"
}

expect {
    # Built-in sum() and round() support
    m0 = update(init(0), 1, "clear")
    m1 = update(m0, 1, "add_code c1 total = sum([10, 20, 30])")
    m2 = update(m1, 1, "add_code c2 res = round(total * 1.5, 2)")
    first_plain_output(m2.cells, "c1") == "60"
        and first_plain_output(m2.cells, "c2") == "90"
}

expect {
    # Reactive cycle detection in Roclet mode via explicit dep command
    m0 = update(init(0), 1, "clear")
    m1 = update(m0, 1, "add_code r1 a = 1")
    m2 = update(m1, 1, "add_code r2 b = 2")
    m3 = update(m2, 1, "dep r1 r2")
    m4 = update(m3, 1, "dep r2 r1")
    m4.cycle_detected and List.len(m4.cycle_nodes) == 2
}

expect {
    # Exports (.ipynb v4, .html, .roc) and import_ipynb round-trip
    m0 = init(0)
    m_ip = update(m0, 1, "export ipynb")
    m_ht = update(m0, 1, "export html")
    m_rc = update(m0, 1, "export roc")
    m_imp = update(update(m0, 1, "clear"), 1, "import_ipynb ${m_ip.last_reply}")
    Str.contains(m_ip.last_reply, "\"nbformat\":4")
        and Str.starts_with(m_ht.last_reply, "<!doctype html>")
        and Str.contains(m_rc.last_reply, "app [main]")
        and first_plain_output(m_imp.cells, "c_derived") == "42"
}

expect {
    # Snapshot / restore round-trip and garbage totality + Semantic JSON + 0-ESC stdio
    m0 = init(0)
    m1 = update(m0, 1, "add_code extra z = result + 8")
    s1 = snapshot(m1)
    r1 = restore(s1)
    bad = restore("<<<not-valid-json>>>")
    v = view(r1)
    st = stdio_view(r1)
    snapshot(r1) == s1
        and records(r1) == records(m1)
        and view(r1) == view(m1)
        and first_plain_output(r1.cells, "extra") == "50"
        and bad.steps == 0
        and Str.contains(v, "\"kind\":\"semantic\"")
        and !Line.has_escape(st)
        and wants(m1) == "{}"
}

expect {
    a = update(update(init(0), 1, "clear"), 1, "add_code r1 1")
    b = update(a, 1, "add_code r2 2")
    c = update(b, 1, "add_code downstream 3")
    d = update(c, 1, "add_code unrelated 4")
    e = update(update(d, 1, "dep r1 r2"), 1, "dep r2 r1")
    run = update(e, 1, "dep downstream r1")
    downstream_blocked = match List.find_first(run.cells, |cell| cell.id == "downstream") {
        Ok(cell) => cell.execution_count == 0 and List.any(cell.outputs, |out| match out {
            ErrOutput(err) => err.ename == "DependencyError"
            _ => Bool.False
        })
        Err(_) => Bool.False
    }
    unrelated_ran = match List.find_first(run.cells, |cell| cell.id == "unrelated") {
        Ok(cell) => cell.execution_count == 1
        Err(_) => Bool.False
    }
    run.cycle_detected
    and run.cycle_nodes == ["r1", "r2"]
    and downstream_blocked
    and unrelated_ran
}

expect {
    # ID Graph emission: seeded cells include auto-dependency edge c_derived -> c_base.
    m0 = init(0)
    m_sum = update(m0, 1, "graph")
    m_exp = update(m0, 1, "graph export")
    exported = stdio_view(m_exp)
    rec = records(m0)
    m_empty = update(update(m0, 1, "clear"), 1, "graph export")
    m_sum.last_reply == "GRAPH cells=3 deps=1"
    and Str.contains(exported, "id.notebook/v1:cell:c_md\ttype\t\"notebook_cell\"")
    and Str.contains(exported, "id.notebook/v1:cell:c_derived\tdepends_on\t\"c_base\"")
    and Str.contains(exported, "id.notebook/v1:cell:c_base\texecution_count\t1")
    and !Line.has_escape(exported)
    and Str.contains(rec, "\"graph_records\":\"id.notebook/v1:cell:c_md\\ttype\\t\\\"notebook_cell\\\"")
    and m_empty.last_reply == "GRAPH_EXPORT empty"
}

expect {
    # Explicit dep edges and JSON escaping of quotes/tabs/newlines in cell sources.
    m1 = update(update(init(0), 1, "clear"), 1, "add_code s1 x = \"a\\\"b\\tc\"")
    m2 = update(m1, 1, "add_code s2 y = 1")
    m3 = update(m2, 1, "dep s2 s1")
    m_exp = update(m3, 1, "graph export")
    g = stdio_view(m_exp)
    Str.contains(g, "id.notebook/v1:cell:s1\tsource\t\"x = \\\"a\\\\\\\"b\\\\tc\\\"\"")
    and Str.contains(g, "id.notebook/v1:cell:s2\tdepends_on\t\"s1\"")
    and !Line.has_escape(g)
}

