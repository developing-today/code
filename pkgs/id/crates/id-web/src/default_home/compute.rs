//! Sandboxed Sheets formula evaluator (`POST /api/sheets/eval`) and
//! Jupyter/Roclet Notebooks runner (`POST /api/notebook/run`).

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use axum::{Json, Router, http::StatusCode, response::IntoResponse, routing::post};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{AppState, templates::html_escape};

// =============================================================================
// Sheets Formula Evaluator (`POST /api/sheets/eval`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct SheetsEvalRequest {
    #[serde(default)]
    cells: BTreeMap<String, Value>,
    #[serde(default)]
    mutations: BTreeMap<String, Value>,
}

fn contains_sandbox_forbidden(src: &str) -> bool {
    let lower = src.to_ascii_lowercase();
    for forbidden in [
        "__import__",
        "subprocess",
        "socket",
        "os.system",
        "os.popen",
        "import os",
        "import sys",
        "open(",
        "eval(",
        "exec(",
    ] {
        if lower.contains(forbidden) {
            return true;
        }
    }
    false
}

fn parse_sheet_range_bounds(range: &str) -> Option<(u8, u32, u8, u32)> {
    let (start, end) = range.split_once(':')?;
    let (c1, r1) = split_cell_ref(start.trim())?;
    let (c2, r2) = split_cell_ref(end.trim())?;
    if c1 > c2 || r1 > r2 || (r2 - r1) > 1000 {
        return None;
    }
    Some((c1, r1, c2, r2))
}

fn format_cell_ref(col: u8, row: u32, buf: &mut [u8; 16]) -> &str {
    let mut digits = [0u8; 10];
    let mut n = row;
    let mut dlen = 0usize;
    loop {
        digits[dlen] = b'0' + u8::try_from(n % 10).unwrap_or(0);
        dlen += 1;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    buf[0] = col;
    for i in 0..dlen {
        buf[1 + i] = digits[dlen - 1 - i];
    }
    std::str::from_utf8(&buf[..=dlen]).unwrap_or("")
}

fn split_cell_ref(s: &str) -> Option<(u8, u32)> {
    let &col = s.as_bytes().first()?;
    if !col.is_ascii_uppercase() {
        return None;
    }
    let row: u32 = s[1..].parse().ok()?;
    if row == 0 {
        return None;
    }
    Some((col, row))
}

/// Maximum recursive expression nesting depth permitted in a single [`ExprParser`].
const MAX_EXPR_DEPTH: usize = 64;

/// Maximum acyclic cell-reference evaluation chain depth permitted in [`eval_sheet_cell`].
const MAX_SHEET_DEPTH: usize = 128;

/// Maximum cumulative call-stack depth shared across nested [`eval_sheet_cell`]
/// and [`ExprParser`] frames so cell chains and expression nesting cannot multiply.
const MAX_COMBINED_DEPTH: usize = 128;

/// Maximum cumulative evaluation operations permitted per `/api/sheets/eval` or
/// `/api/notebook/run` request to bound synchronous CPU work and prevent worker starvation.
const MAX_EVAL_OPS: usize = 100_000;

/// Error returned when a formula evaluation exceeds [`MAX_SHEET_DEPTH`] or [`MAX_COMBINED_DEPTH`].
const CELL_DEPTH_EXCEEDED_ERR: &str = "cell reference depth exceeded";

/// Error returned when a request exceeds [`MAX_EVAL_OPS`].
const EVAL_BUDGET_EXCEEDED_ERR: &str = "evaluation budget exceeded";

fn charge_ops(ops: &mut usize, cost: usize) -> Result<(), String> {
    *ops = ops.saturating_add(cost);
    if *ops > MAX_EVAL_OPS {
        return Err(EVAL_BUDGET_EXCEEDED_ERR.to_owned());
    }
    Ok(())
}

fn charge_op(ops: &mut usize) -> Result<(), String> {
    charge_ops(ops, 1)
}

type IdentResolver<'r> = &'r mut dyn FnMut(&str, usize, &mut usize) -> Result<f64, String>;

struct ExprParser<'a, 'b> {
    input: &'a [u8],
    pos: usize,
    base_depth: usize,
    depth: usize,
    ops: &'b mut usize,
}

impl<'a, 'b> ExprParser<'a, 'b> {
    const fn new(s: &'a str, ops: &'b mut usize) -> Self {
        Self::with_base_depth(s, 0, ops)
    }

    const fn with_base_depth(s: &'a str, base_depth: usize, ops: &'b mut usize) -> Self {
        Self {
            input: s.as_bytes(),
            pos: 0,
            base_depth,
            depth: 0,
            ops,
        }
    }

    const fn current_depth(&self) -> usize {
        self.base_depth.saturating_add(self.depth)
    }

    fn enter_depth(&mut self) -> Result<(), String> {
        charge_op(self.ops)?;
        if self.depth >= MAX_EXPR_DEPTH {
            return Err("expression nesting depth exceeded".to_owned());
        }
        if self.current_depth() >= MAX_COMBINED_DEPTH {
            return Err(CELL_DEPTH_EXCEEDED_ERR.to_owned());
        }
        self.depth += 1;
        Ok(())
    }

    const fn skip_ws(&mut self) {
        while self.pos < self.input.len() && self.input[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    const fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        if self.pos < self.input.len() {
            Some(self.input[self.pos])
        } else {
            None
        }
    }

    fn parse_expr(&mut self, resolve: IdentResolver<'_>) -> Result<f64, String> {
        self.enter_depth()?;
        let res = self.parse_expr_inner(resolve);
        self.depth -= 1;
        res
    }

    fn parse_expr_inner(&mut self, resolve: IdentResolver<'_>) -> Result<f64, String> {
        let mut lhs = self.parse_term(resolve)?;
        while let Some(op) = self.peek() {
            if op == b'+' || op == b'-' {
                charge_op(self.ops)?;
                self.pos += 1;
                let rhs = self.parse_term(resolve)?;
                lhs = if op == b'+' { lhs + rhs } else { lhs - rhs };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_term(&mut self, resolve: IdentResolver<'_>) -> Result<f64, String> {
        let mut lhs = self.parse_unary(resolve)?;
        while let Some(op) = self.peek() {
            if op == b'*' || op == b'/' {
                charge_op(self.ops)?;
                self.pos += 1;
                let rhs = self.parse_unary(resolve)?;
                if op == b'/' {
                    if rhs == 0.0 {
                        return Err("ZeroDivisionError".to_owned());
                    }
                    lhs /= rhs;
                } else {
                    lhs *= rhs;
                }
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self, resolve: IdentResolver<'_>) -> Result<f64, String> {
        if self.peek() == Some(b'-') {
            self.enter_depth()?;
            self.pos += 1;
            let res = self.parse_unary(resolve).map(|v| -v);
            self.depth -= 1;
            return res;
        }
        if self.peek() == Some(b'+') {
            self.enter_depth()?;
            self.pos += 1;
            let res = self.parse_unary(resolve);
            self.depth -= 1;
            return res;
        }
        self.parse_primary(resolve)
    }

    fn parse_primary(&mut self, resolve: IdentResolver<'_>) -> Result<f64, String> {
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let val = self.parse_expr(resolve)?;
                if self.peek() != Some(b')') {
                    return Err("SyntaxError: expected ')'".to_owned());
                }
                self.pos += 1;
                Ok(val)
            }
            Some(b) if b.is_ascii_digit() || b == b'.' => {
                let start = self.pos;
                while self.pos < self.input.len()
                    && (self.input[self.pos].is_ascii_digit() || self.input[self.pos] == b'.')
                {
                    self.pos += 1;
                }
                let slice = std::str::from_utf8(&self.input[start..self.pos])
                    .map_err(|_err| "SyntaxError".to_owned())?;
                slice
                    .parse::<f64>()
                    .map_err(|_err| "SyntaxError".to_owned())
            }
            Some(b) if b.is_ascii_alphabetic() || b == b'_' => {
                let start = self.pos;
                while self.pos < self.input.len()
                    && (self.input[self.pos].is_ascii_alphanumeric() || self.input[self.pos] == b'_')
                {
                    self.pos += 1;
                }
                let ident = std::str::from_utf8(&self.input[start..self.pos])
                    .map_err(|_err| "SyntaxError".to_owned())?;
                if self.peek() == Some(b'(') {
                    self.pos += 1;
                    let res = self.parse_call(ident, resolve)?;
                    if self.peek() != Some(b')') {
                        return Err("SyntaxError: expected ')'".to_owned());
                    }
                    self.pos += 1;
                    Ok(res)
                } else {
                    let call_depth = self.current_depth();
                    resolve(ident, call_depth, self.ops)
                }
            }
            _ => Err("SyntaxError".to_owned()),
        }
    }

    fn parse_call(&mut self, name: &str, resolve: IdentResolver<'_>) -> Result<f64, String> {
        self.enter_depth()?;
        let res = self.parse_call_inner(name, resolve);
        self.depth -= 1;
        res
    }

    fn parse_call_inner(&mut self, name: &str, resolve: IdentResolver<'_>) -> Result<f64, String> {
        let lower = name.to_ascii_lowercase();
        if lower == "sum" {
            let mut total = 0.0;
            let mut cell_buf = [0u8; 16];
            loop {
                charge_op(self.ops)?;
                self.skip_ws();
                let save = self.pos;
                let mut range_end = self.pos;
                while range_end < self.input.len()
                    && (self.input[range_end].is_ascii_alphanumeric()
                        || self.input[range_end] == b':')
                {
                    range_end += 1;
                }
                let candidate = std::str::from_utf8(&self.input[save..range_end]).unwrap_or("");
                if candidate.contains(':')
                    && let Some((c1, r1, c2, r2)) = parse_sheet_range_bounds(candidate)
                {
                    self.pos = range_end;
                    let call_depth = self.current_depth();
                    for c in c1..=c2 {
                        for r in r1..=r2 {
                            charge_op(self.ops)?;
                            let cell_ref = format_cell_ref(c, r, &mut cell_buf);
                            total += resolve(cell_ref, call_depth, self.ops)?;
                        }
                    }
                } else {
                    total += self.parse_expr(resolve)?;
                }
                if self.peek() == Some(b',') {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            return Ok(total);
        }
        if lower == "round" {
            let val = self.parse_expr(resolve)?;
            let digits = if self.peek() == Some(b',') {
                self.pos += 1;
                let d = self.parse_expr(resolve)?;
                #[allow(clippy::cast_possible_truncation)]
                let di = d as i32;
                di
            } else {
                0
            };
            let factor = 10_f64.powi(digits.clamp(-10, 10));
            return Ok((val * factor).round() / factor);
        }
        if lower == "abs" {
            return Ok(self.parse_expr(resolve)?.abs());
        }
        Err(format!("NameError: {name}"))
    }
}

enum VisitState {
    Visiting,
    Value(f64),
    Error(String),
}

struct SheetEvalCtx<'a> {
    raw_index: HashMap<&'a str, &'a str>,
    visit_state: HashMap<&'a str, VisitState>,
    min_depth_exceeded: HashMap<&'a str, usize>,
    values: BTreeMap<String, Value>,
    errors: BTreeMap<String, String>,
    eval_order: Vec<String>,
}

fn eval_literal_cell<'a>(id: &'a str, raw: &str, ctx: &mut SheetEvalCtx<'a>) {
    let trimmed = raw.trim();
    let numeric = if trimmed.is_empty() {
        ctx.values.insert(id.to_owned(), number_to_json(0.0));
        0.0
    } else if let Ok(n) = trimmed.parse::<f64>() {
        ctx.values.insert(id.to_owned(), number_to_json(n));
        if n.is_finite() { n } else { 0.0 }
    } else {
        ctx.values
            .insert(id.to_owned(), Value::String(trimmed.to_owned()));
        0.0
    };
    ctx.visit_state.insert(id, VisitState::Value(numeric));
    ctx.eval_order.push(id.to_owned());
}

fn record_budget_exceeded<'a>(id: &'a str, ctx: &mut SheetEvalCtx<'a>) -> String {
    let formatted = format!("#ERR: {EVAL_BUDGET_EXCEEDED_ERR}");
    ctx.values
        .insert(id.to_owned(), Value::String(formatted.clone()));
    ctx.errors.insert(id.to_owned(), formatted.clone());
    ctx.visit_state
        .insert(id, VisitState::Error(formatted.clone()));
    ctx.eval_order.push(id.to_owned());
    formatted
}

fn eval_sheet_cell<'a>(
    id: &'a str,
    ctx: &mut SheetEvalCtx<'a>,
    depth: usize,
    ops: &mut usize,
) -> Result<f64, String> {
    let max_depth = MAX_SHEET_DEPTH.min(MAX_COMBINED_DEPTH);
    match ctx.visit_state.get(id) {
        Some(VisitState::Visiting) => {
            ctx.values
                .insert(id.to_owned(), Value::String("#CYCLE!".to_owned()));
            ctx.errors.insert(id.to_owned(), "#CYCLE!".to_owned());
            return Err("#CYCLE!".to_owned());
        }
        Some(VisitState::Value(v)) => {
            if depth >= max_depth {
                return Err(CELL_DEPTH_EXCEEDED_ERR.to_owned());
            }
            return Ok(*v);
        }
        Some(VisitState::Error(err)) => {
            if depth >= max_depth {
                return Err(CELL_DEPTH_EXCEEDED_ERR.to_owned());
            }
            return Err(err.clone());
        }
        None => {
            if depth >= max_depth {
                return Err(CELL_DEPTH_EXCEEDED_ERR.to_owned());
            }
        }
    }

    if let Err(e) = charge_op(ops) {
        if depth == 0 {
            return Err(record_budget_exceeded(id, ctx));
        }
        return Err(e);
    }

    if ctx
        .min_depth_exceeded
        .get(id)
        .is_some_and(|&min_d| depth >= min_d)
    {
        return Err(CELL_DEPTH_EXCEEDED_ERR.to_owned());
    }

    ctx.visit_state.insert(id, VisitState::Visiting);
    let raw = ctx.raw_index.get(id).copied().unwrap_or("").trim();

    let result: Result<f64, String> = if let Some(formula) = raw.strip_prefix('=') {
        let scan_cost = formula.len() / 64;
        if scan_cost > 0
            && let Err(e) = charge_ops(ops, scan_cost)
        {
            Err(e)
        } else if contains_sandbox_forbidden(formula) {
            Err("#ERR: sandbox_forbidden".to_owned())
        } else {
            let mut parser = ExprParser::with_base_depth(formula, depth, ops);
            let mut resolver = |dep: &str, call_depth: usize, ops: &mut usize| {
                if dep == id {
                    return Err("#CYCLE!".to_owned());
                }
                if let Some((&dep_key, _)) = ctx.raw_index.get_key_value(dep) {
                    eval_sheet_cell(dep_key, ctx, call_depth, ops)
                } else {
                    Err(format!("NameError: {dep}"))
                }
            };
            match parser.parse_expr(&mut resolver) {
                Ok(v) if v.is_finite() => {
                    if parser.peek().is_some() {
                        Err("SyntaxError".to_owned())
                    } else {
                        Ok(v)
                    }
                }
                Ok(_) => Err("ZeroDivisionError".to_owned()),
                Err(e) => Err(e),
            }
        }
    } else if raw.is_empty() {
        Ok(0.0)
    } else if let Ok(n) = raw.parse::<f64>() {
        Ok(n)
    } else {
        ctx.values
            .insert(id.to_owned(), Value::String(raw.to_owned()));
        ctx.visit_state.insert(id, VisitState::Value(0.0));
        ctx.eval_order.push(id.to_owned());
        return Ok(0.0);
    };

    match result {
        Ok(n) => {
            ctx.values.insert(id.to_owned(), number_to_json(n));
            ctx.visit_state
                .insert(id, VisitState::Value(if n.is_finite() { n } else { 0.0 }));
            ctx.eval_order.push(id.to_owned());
            Ok(n)
        }
        Err(e) if depth > 0 && e == CELL_DEPTH_EXCEEDED_ERR => {
            // Transient caller-budget exhaustion at `depth > 0`: clear the
            // active visiting mark without caching an error so evaluating `id`
            // directly at a shallower depth (e.g. `depth == 0`) still succeeds,
            // while memoizing the minimum failed depth so callers at `>= depth`
            // fail immediately in O(1).
            ctx.visit_state.remove(id);
            ctx.min_depth_exceeded
                .entry(id)
                .and_modify(|min_d| *min_d = (*min_d).min(depth))
                .or_insert(depth);
            Err(e)
        }
        Err(e) => {
            let formatted = if e == "#CYCLE!" || e.starts_with("#ERR:") {
                e
            } else {
                format!("#ERR: {e}")
            };
            ctx.values
                .insert(id.to_owned(), Value::String(formatted.clone()));
            ctx.errors.insert(id.to_owned(), formatted.clone());
            ctx.visit_state
                .insert(id, VisitState::Error(formatted.clone()));
            ctx.eval_order.push(id.to_owned());
            Err(formatted)
        }
    }
}

fn number_to_json(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        #[allow(clippy::cast_possible_truncation)]
        let i = n as i64;
        json!(i)
    } else {
        json!(n)
    }
}

fn eval_sheets_sync(req: SheetsEvalRequest) -> Value {
    let mut raw_cells = BTreeMap::new();
    for (k, v) in req.cells.into_iter().chain(req.mutations) {
        let s = match v {
            Value::String(st) => st,
            other => other.to_string(),
        };
        raw_cells.insert(k, s);
    }

    let raw_index: HashMap<&str, &str> = raw_cells
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let mut ctx = SheetEvalCtx {
        raw_index,
        visit_state: HashMap::with_capacity(raw_cells.len()),
        min_depth_exceeded: HashMap::new(),
        values: BTreeMap::new(),
        errors: BTreeMap::new(),
        eval_order: Vec::with_capacity(raw_cells.len()),
    };
    let mut ops = 0usize;

    // Evaluate cheap literal (non-formula) cells first so they always populate
    // cleanly even if later pathological formulas exhaust MAX_EVAL_OPS.
    for (id, raw) in &raw_cells {
        if !raw.trim().starts_with('=') {
            eval_literal_cell(id.as_str(), raw.as_str(), &mut ctx);
        }
    }

    for (id, raw) in &raw_cells {
        if !raw.trim().starts_with('=')
            || matches!(
                ctx.visit_state.get(id.as_str()),
                Some(VisitState::Value(_) | VisitState::Error(_))
            )
        {
            continue;
        }
        if ops >= MAX_EVAL_OPS {
            let _ = record_budget_exceeded(id.as_str(), &mut ctx);
            continue;
        }
        let _ = eval_sheet_cell(id.as_str(), &mut ctx, 0, &mut ops);
    }

    json!({
        "ok": true,
        "values": ctx.values,
        "errors": ctx.errors,
        "evalOrder": ctx.eval_order
    })
}

async fn api_sheets_eval(Json(req): Json<SheetsEvalRequest>) -> impl IntoResponse {
    match tokio::task::spawn_blocking(move || eval_sheets_sync(req)).await {
        Ok(body) => (StatusCode::OK, Json(body)),
        Err(err) => {
            tracing::error!(error = %err, "sheets evaluation worker task failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": "sheets_eval_failed" })),
            )
        }
    }
}

// =============================================================================
// Notebooks Runner (`POST /api/notebook/run`)
// =============================================================================

#[derive(Debug, Clone, Deserialize)]
struct NotebookCellInput {
    id: String,
    cell_type: String,
    source: Value,
    #[serde(default)]
    deps: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct NotebookRunRequest {
    mode: Option<String>,
    #[serde(default)]
    cells: Vec<NotebookCellInput>,
}

fn notebook_source_string(src: &Value) -> String {
    match src {
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(""),
        other => other.to_string(),
    }
}

/// Iterative heap-allocated post-order DFS over Roclet cell dependencies.
/// Eliminates call-stack recursion so arbitrary-length acyclic `deps` chains
/// cannot overflow the worker thread stack while preserving exact post-order
/// emission and cycle reporting semantics.
fn dfs_notebook<'a>(
    start_id: &'a str,
    by_id: &HashMap<&'a str, &'a NotebookCellInput>,
    visited: &mut HashMap<String, u8>,
    order: &mut Vec<String>,
    cycle_detected: &mut bool,
    cycle_nodes: &mut Vec<String>,
) {
    match visited.get(start_id).copied().unwrap_or(0) {
        2 => return,
        1 => {
            *cycle_detected = true;
            cycle_nodes.push(start_id.to_owned());
            return;
        }
        _ => {}
    }
    visited.insert(start_id.to_owned(), 1);
    let mut stack: Vec<(&'a str, usize)> = vec![(start_id, 0)];

    while let Some((node_id, dep_idx)) = stack.last_mut() {
        let node_id = *node_id;
        let next_dep = by_id
            .get(node_id)
            .and_then(|cell| cell.deps.get(*dep_idx))
            .map(String::as_str);
        if let Some(dep) = next_dep {
            *dep_idx += 1;
            if let Some((&dep_key, _)) = by_id.get_key_value(dep) {
                match visited.get(dep_key).copied().unwrap_or(0) {
                    2 => {}
                    1 => {
                        *cycle_detected = true;
                        cycle_nodes.push(dep_key.to_owned());
                    }
                    _ => {
                        visited.insert(dep_key.to_owned(), 1);
                        stack.push((dep_key, 0));
                    }
                }
            }
        } else {
            stack.pop();
            visited.insert(node_id.to_owned(), 2);
            order.push(node_id.to_owned());
        }
    }
}

fn run_notebook_sync(req: &NotebookRunRequest) -> Value {
    let mode = req.mode.as_deref().unwrap_or("ipynb");
    let by_id: HashMap<&str, &NotebookCellInput> =
        req.cells.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut visited = HashMap::new();
    let mut order = Vec::new();
    let mut cycle_detected = false;
    let mut cycle_nodes = Vec::new();

    if mode == "roclet" {
        for c in &req.cells {
            dfs_notebook(
                &c.id,
                &by_id,
                &mut visited,
                &mut order,
                &mut cycle_detected,
                &mut cycle_nodes,
            );
        }
    } else {
        for c in &req.cells {
            order.push(c.id.clone());
        }
    }

    let mut env: HashMap<String, f64> = HashMap::new();
    let mut exec_counter = 0u64;
    let mut executed: HashMap<String, Value> = HashMap::new();
    let mut ops = 0usize;

    for id in &order {
        let Some(&cell) = by_id.get(id.as_str()) else {
            continue;
        };
        let src = notebook_source_string(&cell.source);
        if cell.cell_type != "code" {
            executed.insert(
                id.clone(),
                json!({
                    "id": cell.id,
                    "cell_type": cell.cell_type,
                    "source": src,
                    "deps": cell.deps
                }),
            );
            continue;
        }
        exec_counter += 1;
        let outputs = if contains_sandbox_forbidden(&src) {
            vec![json!({
                "output_type": "error",
                "ename": "SandboxError",
                "evalue": "ambient filesystem/network access forbidden without capability grant",
                "traceback": [
                    "Traceback (most recent call last):",
                    format!("  Cell {id}"),
                    "SandboxError: ambient access forbidden"
                ]
            })]
        } else if ops >= MAX_EVAL_OPS {
            vec![json!({
                "output_type": "error",
                "ename": "EvalError",
                "evalue": EVAL_BUDGET_EXCEEDED_ERR,
                "traceback": [
                    "Traceback (most recent call last):",
                    format!("  Cell {id}, line 1"),
                    format!("EvalError: {EVAL_BUDGET_EXCEEDED_ERR}")
                ]
            })]
        } else {
            let trimmed = src.trim();
            let (assign_var, expr_str) = trimmed.split_once('=').map_or((None, trimmed), |(l, r)| {
                let lhs = l.trim();
                if !lhs.is_empty()
                    && lhs
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    (Some(lhs.to_owned()), r.trim())
                } else {
                    (None, trimmed)
                }
            });
            let scan_cost = expr_str.len() / 64;
            let eval_res = if scan_cost > 0 {
                charge_ops(&mut ops, scan_cost)
            } else {
                Ok(())
            }
            .and_then(|()| {
                let mut parser = ExprParser::new(expr_str, &mut ops);
                let mut resolver = |var: &str, _depth: usize, _ops: &mut usize| {
                    env.get(var)
                        .copied()
                        .ok_or_else(|| format!("NameError: name '{var}' is not defined"))
                };
                parser.parse_expr(&mut resolver)
            });
            match eval_res {
                Ok(val) if val.is_finite() => {
                    if let Some(var_name) = assign_var {
                        env.insert(var_name, val);
                    }
                    let plain = number_to_json(val).to_string();
                    vec![json!({
                        "output_type": "execute_result",
                        "execution_count": exec_counter,
                        "data": { "text/plain": plain },
                        "metadata": {}
                    })]
                }
                Err(e) if e == "ZeroDivisionError" => vec![json!({
                    "output_type": "error",
                    "ename": "ZeroDivisionError",
                    "evalue": "division by zero",
                    "traceback": [
                        "Traceback (most recent call last):",
                        format!("  Cell {id}, line 1"),
                        "ZeroDivisionError: division by zero"
                    ]
                })],
                Ok(_) => vec![json!({
                    "output_type": "error",
                    "ename": "ZeroDivisionError",
                    "evalue": "division by zero",
                    "traceback": [
                        "Traceback (most recent call last):",
                        format!("  Cell {id}, line 1"),
                        "ZeroDivisionError: division by zero"
                    ]
                })],
                Err(e) => vec![json!({
                    "output_type": "error",
                    "ename": "EvalError",
                    "evalue": e,
                    "traceback": [
                        "Traceback (most recent call last):",
                        format!("  Cell {id}, line 1"),
                        format!("EvalError: {e}")
                    ]
                })],
            }
        };

        executed.insert(
            id.clone(),
            json!({
                "id": cell.id,
                "cell_type": cell.cell_type,
                "source": src,
                "deps": cell.deps,
                "execution_count": exec_counter,
                "outputs": outputs
            }),
        );
    }

    let out_cells: Vec<Value> = req
        .cells
        .iter()
        .filter_map(|c| executed.get(&c.id).cloned())
        .collect();
    let ipynb_export = serde_json::to_string(&json!({
        "nbformat": 4,
        "nbformat_minor": 5,
        "metadata": {},
        "cells": out_cells
    }))
    .unwrap_or_default();
    let mut html_sections = String::new();
    for c in &out_cells {
        let cid = c.get("id").and_then(Value::as_str).unwrap_or("");
        let csrc = c.get("source").and_then(Value::as_str).unwrap_or("");
        let _ = write!(
            html_sections,
            "<section data-cell=\"{}\">{}</section>",
            html_escape(cid),
            html_escape(csrc)
        );
    }
    let html_export =
        format!("<!doctype html><html><body><main>{html_sections}</main></body></html>");
    let roc_export = format!(
        "app [main] {{ pf: platform \"roc-stdio\" }}\nmain = \"{}\"\n",
        order.join(" -> ")
    );

    json!({
        "ok": true,
        "nbformat": 4,
        "nbformat_minor": 5,
        "metadata": { "kernel": "roclet-python-sandbox" },
        "executionOrder": order,
        "cycleDetected": cycle_detected,
        "cycleNodes": cycle_nodes,
        "cells": out_cells,
        "exports": {
            "ipynb": ipynb_export,
            "html": html_export,
            "roc": roc_export
        }
    })
}

async fn api_notebook_run(Json(req): Json<NotebookRunRequest>) -> impl IntoResponse {
    match tokio::task::spawn_blocking(move || run_notebook_sync(&req)).await {
        Ok(body) => (StatusCode::OK, Json(body)),
        Err(err) => {
            tracing::error!(error = %err, "notebook execution worker task failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": "notebook_run_failed" })),
            )
        }
    }
}


pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/sheets/eval", post(api_sheets_eval))
        .route("/api/notebook/run", post(api_notebook_run))
}
