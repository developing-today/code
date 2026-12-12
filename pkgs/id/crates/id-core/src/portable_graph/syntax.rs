//! Read-only MATCH syntax for selecting portable graph IDs.
//!
//! Parse into the same request an app can construct directly. Values are
//! literals only. Nothing in the input is interpreted as SQL or code.

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Map, Value, json};

struct Reader<'a>(&'a str);

fn word_char(c: char) -> bool {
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

    fn hops(&mut self) -> Result<Vec<Value>> {
        let mut steps = Vec::new();
        let mut left = self.node()?;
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
                return Ok(steps);
            }
        }
    }
}

/// Convert one bounded MATCH statement to a validated, ID-returning query.
/// A variable and its explicit `.id` form select the same descriptor.
pub fn parse(text: &str) -> Result<Value> {
    ensure!(text.len() <= 16 << 10, "MATCH exceeds 16 KiB");
    let mut r = Reader(text);
    ensure!(r.keyword("MATCH"), "expected MATCH");
    let hops = r.hops()?;
    let mut bindings = Map::new();
    let mut filters = Vec::new();
    if r.keyword("WHERE") {
        for i in 0..=16 {
            ensure!(i < 16, "at most 16 predicates");
            let var = r.name()?;
            r.require(".")?;
            let key = r.name()?;
            r.require("=")?;
            let value = r.scalar()?;
            if key == "id" {
                ensure!(
                    bindings.get(&var).is_none_or(|old| old == &value),
                    "contradictory ID filters"
                );
                bindings.insert(var, value);
            } else {
                filters.push(json!({"var":var, "key":key, "value":value}));
            }
            if !r.keyword("AND") {
                break;
            }
        }
    }
    ensure!(r.keyword("RETURN"), "expected RETURN");
    let mut output = Vec::new();
    loop {
        ensure!(output.len() < 32, "at most 32 return fields");
        output.push(r.name()?);
        if r.take(".") {
            ensure!(r.name()? == "id", "RETURN requires variables or .id");
        }
        if !r.take(",") {
            break;
        }
    }
    let limit = if r.keyword("LIMIT") {
        r.integer()?
    } else {
        100
    };
    r.skip();
    ensure!(r.0.is_empty(), "unexpected trailing input");
    let request = json!({
        "match":hops, "bind":bindings, "where":filters, "return":output, "limit":limit,
    });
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
            " RETURN a.label",
            " RETURN z",
            " WHERE a.id='bad' RETURN a",
            " WHERE a.x=1 AND a.x=true RETURN a",
            " WHERE a.x=9007199254740992 RETURN a",
            " WHERE a.x='\\t",
            " WHERE a.`x\0y`=0 RETURN a",
            " WHERE a.x=1RETURN a",
            " WHERE a.x=1 OR b.x=1 RETURN a",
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
