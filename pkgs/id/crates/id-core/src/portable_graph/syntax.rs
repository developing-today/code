//! Read-only MATCH syntax for selecting IDs and projecting graph properties.
//!
//! Parse into the same request an app can construct directly. Nothing
//! in the input is interpreted as SQL or executable code.

use std::collections::BTreeSet;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Map, Value, json};

struct Reader<'a>(&'a str);

const fn word_char(c: char) -> bool {
    c == '_' || c.is_ascii_alphanumeric()
}

impl Reader<'_> {
    fn skip(&mut self) {
        self.0 = self.0.trim_start_matches([' ', '\t', '\r', '\n']);
    }

    fn take(&mut self, token: &str) -> bool {
        self.skip();
        if let Some(tail) = self.0.strip_prefix(token) {
            self.0 = tail;
            return true;
        }
        false
    }

    fn require(&mut self, token: &str) -> Result<()> {
        ensure!(self.take(token), "expected {token}");
        Ok(())
    }

    fn keyword(&mut self, word: &str) -> bool {
        self.skip();
        if let Some((head, tail)) = self.0.split_at_checked(word.len())
            && head.eq_ignore_ascii_case(word)
            && !tail.starts_with(word_char)
        {
            self.0 = tail;
            return true;
        }
        false
    }

    fn quoted(&mut self) -> Result<String> {
        let mut chars = self.0.chars();
        let delimiter = chars.next().context("missing delimiter")?;
        let mut out = String::new();
        while let Some(c) = chars.next() {
            if c == delimiter {
                if !chars.as_str().starts_with(delimiter) {
                    self.0 = chars.as_str();
                    return Ok(out);
                }
                let _ = chars.next();
            }
            if c == '\\' && delimiter != '`' {
                out.push(match chars.next() {
                    Some('n') => '\n',
                    Some('r') => '\r',
                    Some('t') => '\t',
                    Some(ch @ ('\\' | '\'' | '"')) => ch,
                    _ => bail!("invalid string escape"),
                });
            } else {
                out.push(c);
            }
        }
        bail!("unterminated quoted token")
    }

    fn name(&mut self) -> Result<String> {
        self.skip();
        if self.0.starts_with('`') {
            let name = self.quoted()?;
            ensure!(
                (1..=128).contains(&name.len())
                    && name.trim() == name
                    && !name.chars().any(|c| c.is_control()
                        || crate::is_format_char(c)
                        || (c.is_whitespace() && c != ' ')),
                "invalid quoted identifier"
            );
            Ok(name)
        } else {
            let tail = self.0.trim_start_matches(word_char);
            let name = &self.0[..self.0.len() - tail.len()];
            ensure!(
                (1..=128).contains(&name.len()) && !name.starts_with(|c: char| c.is_ascii_digit()),
                "expected an identifier of at most 128 bytes"
            );
            self.0 = tail;
            Ok(name.to_owned())
        }
    }

    fn integer(&mut self) -> Result<i64> {
        self.skip();
        let digits = self.0.strip_prefix('-').unwrap_or(self.0);
        let tail = digits.trim_start_matches(|c: char| c.is_ascii_digit());
        let len = digits.len() - tail.len();
        ensure!(
            (1..=16).contains(&len)
                && (len == 1 || !digits.starts_with('0'))
                && !tail.starts_with(word_char),
            "expected a safe integer"
        );
        let value = self.0[..self.0.len() - tail.len()].parse::<i64>()?;
        ensure!(value.unsigned_abs() < 1 << 53, "unsafe integer");
        self.0 = tail;
        Ok(value)
    }

    fn scalar(&mut self) -> Result<Value> {
        self.skip();
        if self.0.starts_with(['\'', '"']) {
            let text = self.quoted()?;
            ensure!(text.len() <= 4096, "string exceeds 4096 bytes");
            Ok(Value::String(text))
        } else if self.keyword("TRUE") {
            Ok(Value::Bool(true))
        } else if self.keyword("FALSE") {
            Ok(Value::Bool(false))
        } else {
            Ok(Value::from(self.integer()?))
        }
    }

    fn node(&mut self) -> Result<String> {
        self.require("(")?;
        let name = self.name()?;
        self.require(")")?;
        Ok(name)
    }

    fn pattern(&mut self) -> Result<(Option<String>, Vec<Value>)> {
        let mut steps = Vec::new();
        let mut left = self.node()?;
        self.skip();
        if !self.0.starts_with(['-', '~', '<']) {
            return Ok((Some(left), steps));
        }
        loop {
            ensure!(steps.len() < 6, "at most six hops");
            let start = if self.take("<-") {
                "in"
            } else if self.take("~") {
                "undirected"
            } else {
                self.require("-")?;
                "either"
            };
            self.require("[")?;
            let edge = self.name()?;
            let mut step = json!({"from":left, "edge":edge});
            if self.take(":") {
                step["relation"] = Value::String(self.name()?);
            }
            self.require("]")?;
            let direction = if start == "either" && self.take("->") {
                "out"
            } else {
                self.require(if start == "undirected" { "~" } else { "-" })?;
                start
            };
            let right = self.node()?;
            step["to"] = Value::String(right.clone());
            step["direction"] = Value::from(direction);
            steps.push(step);
            if self.take(",") {
                left = self.node()?;
            } else if self.0.starts_with(['-', '~']) || self.0.starts_with("<-") {
                left = right;
            } else {
                return Ok((None, steps));
            }
        }
    }

    fn field(&mut self) -> Result<Value> {
        let var = self.name()?;
        self.require(".")?;
        Ok(json!({"var":var,"key":self.name()?}))
    }

    fn operand(&mut self) -> Result<Value> {
        self.skip();
        if self.0.starts_with(['\'', '"', '-']) || self.0.starts_with(|c: char| c.is_ascii_digit())
        {
            return self.scalar();
        }
        // A variable may itself be named true or false.
        let mut ahead = Reader(self.0);
        if (ahead.keyword("TRUE") || ahead.keyword("FALSE")) && !ahead.take(".") {
            return self.scalar();
        }
        self.field()
    }

    fn comparison(&mut self) -> Result<Value> {
        let left = self.field()?;
        if self.keyword("IS") {
            let present = self.keyword("NOT");
            ensure!(self.keyword("NULL"), "expected NULL");
            let expr = json!({"op":"exists","left":left});
            return Ok(if present { expr } else { json!({"not":expr}) });
        }
        if self.keyword("IN") {
            self.require("[")?;
            let mut values = Vec::new();
            loop {
                ensure!(values.len() < 64, "at most 64 IN values");
                values.push(self.scalar()?);
                if !self.take(",") {
                    break;
                }
            }
            self.require("]")?;
            return Ok(json!({"op":"in","left":left,"right":values}));
        }
        let op = if self.take("=") {
            "eq"
        } else if self.take("!=") || self.take("<>") {
            "ne"
        } else if self.take("<=") {
            "le"
        } else if self.take(">=") {
            "ge"
        } else if self.take("<") {
            "lt"
        } else if self.take(">") {
            "gt"
        } else if self.keyword("CONTAINS") {
            "contains"
        } else if self.keyword("STARTS") {
            ensure!(self.keyword("WITH"), "expected WITH");
            "starts"
        } else if self.keyword("ENDS") {
            ensure!(self.keyword("WITH"), "expected WITH");
            "ends"
        } else {
            bail!("expected comparison operator")
        };
        Ok(json!({"op":op,"left":left,"right":self.operand()?}))
    }

    // Precedence is NOT, then AND, then OR. Flat lists use loops. Both
    // parenthesized expressions and unary negations consume a nesting level.
    fn unary(&mut self, depth: usize) -> Result<Value> {
        ensure!(depth <= 12, "predicate nesting limit");
        if self.take("(") {
            let expr = self.expression(depth + 1)?;
            self.require(")")?;
            return Ok(expr);
        }
        let mut ahead = Reader(self.0);
        if ahead.keyword("NOT") && !ahead.take(".") {
            self.0 = ahead.0;
            return Ok(json!({"not":self.unary(depth + 1)?}));
        }
        self.comparison()
    }

    fn conjunction(&mut self, depth: usize) -> Result<Value> {
        let first = self.unary(depth)?;
        if !self.keyword("AND") {
            return Ok(first);
        }
        let mut terms = vec![first];
        loop {
            ensure!(terms.len() < 64, "too many AND terms");
            terms.push(self.unary(depth)?);
            if !self.keyword("AND") {
                return Ok(json!({"and":terms}));
            }
        }
    }

    fn expression(&mut self, depth: usize) -> Result<Value> {
        let first = self.conjunction(depth)?;
        if !self.keyword("OR") {
            return Ok(first);
        }
        let mut terms = vec![first];
        loop {
            ensure!(terms.len() < 64, "too many OR terms");
            terms.push(self.conjunction(depth)?);
            if !self.keyword("OR") {
                return Ok(json!({"or":terms}));
            }
        }
    }

    fn column(&mut self) -> Result<Value> {
        let mut var = self.name()?;
        let aggregate = self.take("(");
        let mut agg = String::new();
        if aggregate {
            agg = var.to_ascii_lowercase();
            ensure!(
                matches!(
                    agg.as_str(),
                    "count" | "sum" | "min" | "max" | "avg" | "collect"
                ),
                "unknown aggregate"
            );
            if agg == "count" && self.take("*") {
                self.require(")")?;
                return Ok(json!({"agg":"count","as":"count(*)"}));
            }
            var = self.name()?;
        }
        let key = if self.take(".") {
            self.name()?
        } else {
            "id".to_string()
        };
        let label = if key == "id" {
            var.clone()
        } else {
            format!("{var}.{key}")
        };
        if aggregate {
            self.require(")")?;
            Ok(json!({"var":var,"key":key,"agg":agg,"as":format!("{agg}({label})")}))
        } else {
            Ok(json!({"var":var,"key":key,"as":label}))
        }
    }

    fn projection(&mut self, request: &mut Value) -> Result<()> {
        let mut ahead = Reader(self.0);
        let distinct = ahead.keyword("DISTINCT")
            && !ahead.0.trim_start().starts_with(['.', ','])
            && !ahead.0.trim_start().is_empty()
            && !["AS", "LIMIT", "SKIP", "ORDER"]
                .iter()
                .any(|word| Reader(ahead.0).keyword(word));
        if distinct {
            self.0 = ahead.0;
        }
        let mut select = Vec::new();
        let mut view = distinct;
        loop {
            ensure!(select.len() < 32, "at most 32 return fields");
            let mut field = self.column()?;
            view |= field["key"] != "id" || field.get("agg").is_some();
            if self.keyword("AS") {
                field["as"] = Value::String(self.name()?);
                view = true;
            }
            select.push(field);
            if !self.take(",") {
                break;
            }
        }
        let mut order = Vec::new();
        if self.keyword("ORDER") {
            ensure!(self.keyword("BY"), "expected BY");
            view = true;
            loop {
                ensure!(order.len() < 32, "too many order keys");
                let by = self.column()?;
                let desc = self.keyword("DESC");
                if !desc {
                    self.keyword("ASC");
                }
                order.push(json!({"by":by["as"],"desc":desc}));
                if !self.take(",") {
                    break;
                }
            }
        }
        let skip = if self.keyword("SKIP") {
            view = true;
            self.integer()?
        } else {
            0
        };
        if view {
            let mut names = BTreeSet::new();
            if let Some(scan) = request["scan"].as_str() {
                names.insert(scan);
            }
            for hop in request["match"].as_array().into_iter().flatten() {
                for key in ["from", "edge", "to"] {
                    names.insert(hop[key].as_str().context("expected pattern variable")?);
                }
            }
            request["return"] = json!(names);
            request["view"] =
                json!({"select":select,"order":order,"distinct":distinct,"skip":skip});
        } else {
            request["return"] =
                Value::Array(select.into_iter().map(|v| v["var"].clone()).collect());
        }
        Ok(())
    }
}

// Keep required equalities in the original bind/where contract, preserving
// indexed ID anchors. Never extract a condition from inside OR or NOT.
fn lower(
    expr: &Value,
    bindings: &mut Map<String, Value>,
    filters: &mut Vec<Value>,
    remaining: &mut Vec<Value>,
) -> Result<()> {
    if let Some(terms) = expr["and"].as_array() {
        for term in terms {
            lower(term, bindings, filters, remaining)?;
        }
    } else if expr["op"] == "eq" && !expr["right"].is_object() {
        let field = &expr["left"];
        let var = field["var"].as_str().context("expected variable")?;
        let value = &expr["right"];
        if field["key"] == "id" {
            ensure!(
                bindings.get(var).is_none_or(|old| old == value),
                "contradictory ID filters"
            );
            bindings.insert(var.to_owned(), value.clone());
        } else {
            filters.push(json!({"var":var,"key":field["key"],"value":value}));
        }
    } else {
        remaining.push(expr.clone());
    }
    Ok(())
}

/// Convert one bounded MATCH statement to a validated graph query.
/// A variable and its explicit `.id` form select the same descriptor.
pub fn parse(text: &str) -> Result<Value> {
    ensure!(text.len() <= 16 << 10, "MATCH exceeds 16 KiB");
    let mut r = Reader(text);
    ensure!(r.keyword("MATCH"), "expected MATCH");
    let (scan, hops) = r.pattern()?;
    let mut bindings = Map::new();
    let mut filters = Vec::new();
    let mut remaining = Vec::new();
    if r.keyword("WHERE") {
        lower(
            &r.expression(0)?,
            &mut bindings,
            &mut filters,
            &mut remaining,
        )?;
    }
    ensure!(r.keyword("RETURN"), "expected RETURN");
    let mut request = json!({"match":hops, "bind":bindings, "where":filters});
    if let Some(name) = scan {
        request["scan"] = Value::String(name);
    }
    match remaining.len() {
        0 => {}
        1 => request["filter"] = remaining.remove(0),
        _ => request["filter"] = json!({"and":remaining}),
    }
    r.projection(&mut request)?;
    let limit = if r.keyword("LIMIT") {
        r.integer()?
    } else {
        100
    };
    r.skip();
    ensure!(r.0.is_empty(), "unexpected trailing input");
    request["limit"] = Value::from(limit);
    super::query::validate_query(&request)?;
    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syntax_lowers_to_the_direct_app_contract() -> Result<()> {
        // Oracle: an app issuing the same query through the JSON API.
        let id = crate::portable_graph::cid(b"anchor");
        let parsed = parse(&format!(
            "mAtCh (a)-[e:`copy-of``β`]->(b), (x)-[s:supports]->(e)
             WHERE a.id='{id}' AND s.score=-91 AND x.ok=TRUE
             AND e.`user key`='it''s\\nready' RETURN e.id,s LIMIT 5"
        ))?;
        assert_eq!(
            parsed,
            json!({
                "match":[
                    {"from":"a","edge":"e","to":"b","direction":"out","relation":"copy-of`β"},
                    {"from":"x","edge":"s","to":"e","direction":"out","relation":"supports"}
                ],
                "bind":{"a":id},
                "where":[
                    {"var":"s","key":"score","value":-91},
                    {"var":"x","key":"ok","value":true},
                    {"var":"e","key":"user key","value":"it's\nready"}
                ],
                "return":["e","s"],
                "limit":5
            })
        );
        Ok(())
    }

    #[test]
    fn chains_equal_explicit_joins() -> Result<()> {
        // Oracle: the same trail in two syntaxes for all sixteen pairs.
        let arcs = [
            ("-", "->", "out"),
            ("<-", "-", "in"),
            ("-", "-", "either"),
            ("~", "~", "undirected"),
        ];
        for (start, end, first) in arcs {
            for (left, right, second) in arcs {
                let head = format!("MATCH (a){start}[e]{end}(b)");
                let tail = format!("{left}[f]{right}(c) RETURN f");
                let row = parse(&format!("{head} {tail}"))?;
                assert_eq!(row, parse(&format!("{head}, (b){tail}"))?);
                assert_eq!(row["match"][0]["direction"], first);
                assert_eq!(row["match"][1]["direction"], second);
                assert_eq!(row["limit"], 100);
            }
        }
        Ok(())
    }

    #[test]
    fn test_predicate_precedence_and_anchors() -> Result<()> {
        // Oracle: boolean precedence keeps the entire OR subtree together.
        // Only equality conditions that must hold on every branch may bind IDs.
        let id = crate::portable_graph::cid(b"anchor");
        let req = parse(&format!(
            "MATCH (a)-[e:knows]->(b) WHERE a.id='{id}' AND e.live=true
             AND (a.score >= b.score OR NOT a.name IS NULL AND e.tag IN ['x','y'])
             RETURN a,e"
        ))?;
        assert_eq!(req["bind"], json!({"a":id}));
        assert_eq!(req["where"], json!([{"var":"e","key":"live","value":true}]));
        assert_eq!(
            req["filter"],
            json!({"or":[
                {"op":"ge","left":{"var":"a","key":"score"},"right":{"var":"b","key":"score"}},
                {"and":[
                    {"not":{"not":{"op":"exists","left":{"var":"a","key":"name"}}}},
                    {"op":"in","left":{"var":"e","key":"tag"},"right":["x","y"]}
                ]}
            ]})
        );
        let req = parse(&format!(
            "MATCH (a) WHERE a.id='{id}' OR a.name CONTAINS 'Ada' RETURN a"
        ))?;
        assert_eq!(req["bind"], json!({}));
        assert_eq!(req["filter"]["or"][0]["op"], "eq");
        assert_eq!(req["filter"]["or"][1]["op"], "contains");
        Ok(())
    }

    #[test]
    fn test_scan_loop_and_grouped_projection() -> Result<()> {
        // Oracle: a scan includes one free variable. A directed self-loop
        // binds the same endpoint twice and must keep only one copy in return.
        let scan = parse("MATCH (n) RETURN DISTINCT n.label ORDER BY n.label SKIP 2 LIMIT 3")?;
        assert_eq!(scan["scan"], "n");
        assert_eq!(scan["match"], json!([]));
        assert_eq!(scan["return"], json!(["n"]));
        assert_eq!(
            scan["view"],
            json!({
                "select":[{"var":"n","key":"label","as":"n.label"}],
                "order":[{"by":"n.label","desc":false}],"distinct":true,"skip":2
            })
        );
        assert_eq!(scan["limit"], 3);
        let req = parse(
            "MATCH (n)-[e:r]->(n) RETURN n.id, SUM(e.score) AS total,
            COUNT(*) AS hits ORDER BY total DESC, n ASC",
        )?;
        assert_eq!(req["return"], json!(["e", "n"]));
        assert_eq!(
            req["view"]["select"],
            json!([
                {"var":"n","key":"id","as":"n"},
                {"var":"e","key":"score","agg":"sum","as":"total"},
                {"agg":"count","as":"hits"}
            ])
        );
        assert_eq!(
            req["view"]["order"],
            json!([
                {"by":"total","desc":true},{"by":"n","desc":false}
            ])
        );
        Ok(())
    }

    #[test]
    fn test_bounded_predicate_syntax() -> Result<()> {
        // Oracle: every accepted spelling maps to a single typed operation,
        // including both spellings of inequality. Extra nesting must fail.
        for (spelling, op) in [
            ("<", "lt"),
            ("<=", "le"),
            (">", "gt"),
            (">=", "ge"),
            ("<>", "ne"),
            ("!=", "ne"),
            ("STARTS WITH", "starts"),
            ("ENDS WITH", "ends"),
            ("CONTAINS", "contains"),
        ] {
            let req = parse(&format!("MATCH (a) WHERE a.x {spelling} 'text' RETURN a"))?;
            assert_eq!(req["filter"]["op"], op);
        }
        assert!(
            parse(&format!(
                "MATCH (a) WHERE {}a.x=1 RETURN a",
                "NOT ".repeat(48)
            ))
            .is_err()
        );
        assert!(
            parse(&format!(
                "MATCH (a) WHERE {}a.x=1{} RETURN a",
                "(".repeat(48),
                ")".repeat(48)
            ))
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn malformed_or_unsupported_inputs_are_never_partial_queries() -> Result<()> {
        // Oracle: additional clauses, widened selections and contradictory
        // filters cannot silently change the planned set of shared IDs.
        let head = "MATCH(a)-[e]->(b)";
        for suffix in [
            " RETURN a; DELETE b",
            " RETURN a LIMIT 1001",
            " RETURN a LIMIT 0",
            " RETURN a LIMIT 01",
            " RETURN a,a.id",
            " RETURN a.label AS duplicate,e.note AS duplicate",
            " RETURN a.label ORDER BY missing",
            " RETURN MAX(*)",
            " RETURN DELETE(a)",
            " RETURN a SKIP -1",
            " RETURN z",
            " WHERE a.id='bad' RETURN a",
            " WHERE a.x=1 AND a.x=true RETURN a",
            " WHERE a.x=9007199254740992 RETURN a",
            " WHERE a.x='\\t",
            " WHERE a.`x\0y`=0 RETURN a",
            " WHERE a.x=1RETURN a",
            " WHERE a.x=1 OR b.x=1 OR RETURN a",
            " WHERE a.x=1 OR z.x=1 RETURN a",
            " WHERE a.x IN [] RETURN a",
            " WHERE a.x STARTS b.x RETURN a",
            " WHERE a.x IS b.x RETURN a",
            " WHERE a.x IS NOT NULL AND RETURN a",
            ",(x)-[f]-(y) RETURN e",
            "-[e]->(c) RETURN b",
        ] {
            assert!(parse(&format!("{head}{suffix}")).is_err(), "{suffix:?}");
        }
        let six = format!("{head}-[f]->(c)-[g]->(d)-[h]->(i)-[j]->(k)-[l]->(m)");
        parse(&format!("{six} RETURN m LIMIT 1000"))?;
        assert!(parse(&format!("{six}-[n]->(p) RETURN p")).is_err());
        Ok(())
    }
}
