//! Strict JSON parsing and manifest field decoding for host deployments.

use super::*;

// --- JSON duplicate-key-rejecting parser ------------------------------------

/// Parse JSON text into `serde_json::Value` while rejecting duplicate keys inside
/// any object at any nesting depth up to `MAX_JSON_DEPTH` (mirrors `deploy.py`'s
/// `_no_duplicate_keys`).
pub fn parse_json_no_duplicates(input: &str) -> Result<Value, RefusalReason> {
    let mut parser = StrictJsonParser {
        bytes: input.as_bytes(),
        pos: 0,
        depth: 0,
    };
    let val = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(RefusalReason::InvalidJson {
            detail: format!("trailing bytes at offset {}", parser.pos),
        });
    }
    Ok(val)
}

struct StrictJsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> StrictJsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<Value, RefusalReason> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(Value::String),
            Some(b't' | b'f' | b'n' | b'-' | b'0'..=b'9') => self.parse_scalar(),
            Some(b) => Err(RefusalReason::InvalidJson {
                detail: format!("unexpected byte {:?} at offset {}", b as char, self.pos),
            }),
            None => Err(RefusalReason::InvalidJson {
                detail: "unexpected end of input".into(),
            }),
        }
    }

    fn enter_container(&mut self) -> Result<(), RefusalReason> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err(RefusalReason::InvalidJson {
                detail: format!("JSON nesting depth exceeds maximum of {MAX_JSON_DEPTH}"),
            });
        }
        self.depth += 1;
        Ok(())
    }

    fn parse_object(&mut self) -> Result<Value, RefusalReason> {
        self.enter_container()?;
        self.pos += 1; // '{'
        let res = self.parse_object_inner();
        self.depth -= 1;
        res
    }

    fn parse_object_inner(&mut self) -> Result<Value, RefusalReason> {
        let mut map = Map::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(RefusalReason::InvalidJson {
                    detail: format!("expected object key string at offset {}", self.pos),
                });
            }
            let key = self.parse_string()?;
            if map.contains_key(&key) {
                return Err(RefusalReason::DuplicateJsonKey { key });
            }
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(RefusalReason::InvalidJson {
                    detail: format!("expected ':' after key {key:?} at offset {}", self.pos),
                });
            }
            self.pos += 1;
            let val = self.parse_value()?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(map));
                }
                _ => {
                    return Err(RefusalReason::InvalidJson {
                        detail: format!("expected ',' or '}}' at offset {}", self.pos),
                    });
                }
            }
        }
    }

    fn parse_array(&mut self) -> Result<Value, RefusalReason> {
        self.enter_container()?;
        self.pos += 1; // '['
        let res = self.parse_array_inner();
        self.depth -= 1;
        res
    }

    fn parse_array_inner(&mut self) -> Result<Value, RefusalReason> {
        let mut arr = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(arr));
        }
        loop {
            arr.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(arr));
                }
                _ => {
                    return Err(RefusalReason::InvalidJson {
                        detail: format!("expected ',' or ']' at offset {}", self.pos),
                    });
                }
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, RefusalReason> {
        let start = self.pos;
        self.pos += 1; // opening '"'
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'\\' => {
                    self.pos += 1;
                    if self.pos >= self.bytes.len() {
                        return Err(RefusalReason::InvalidJson {
                            detail: "unterminated escape sequence".into(),
                        });
                    }
                    self.pos += 1;
                }
                b'"' => {
                    self.pos += 1;
                    let slice = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| {
                        RefusalReason::InvalidJson {
                            detail: format!("invalid utf-8: {e}"),
                        }
                    })?;
                    return serde_json::from_str(slice).map_err(|e| RefusalReason::InvalidJson {
                        detail: e.to_string(),
                    });
                }
                _ => self.pos += 1,
            }
        }
        Err(RefusalReason::InvalidJson {
            detail: "unterminated string literal".into(),
        })
    }

    fn parse_scalar(&mut self) -> Result<Value, RefusalReason> {
        let start = self.pos;
        while self.pos < self.bytes.len()
            && !matches!(
                self.bytes[self.pos],
                b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}' | b']'
            )
        {
            self.pos += 1;
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| {
            RefusalReason::InvalidJson {
                detail: format!("invalid utf-8: {e}"),
            }
        })?;
        serde_json::from_str(slice).map_err(|e| RefusalReason::InvalidJson {
            detail: e.to_string(),
        })
    }
}

// --- JSON field extraction helpers ------------------------------------------

pub(super) fn expect_string(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> String {
    match obj.get(field) {
        Some(Value::String(s)) => s.clone(),
        _ => {
            errs.push(RefusalReason::InvalidField {
                field: field.into(),
                reason: "must be a string".into(),
            });
            String::new()
        }
    }
}

pub(super) fn expect_opt_string(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> Option<String> {
    match obj.get(field) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => {
            errs.push(RefusalReason::InvalidField {
                field: field.into(),
                reason: "must be a string".into(),
            });
            None
        }
    }
}

pub(super) fn expect_opt_nullable_string(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> Option<String> {
    expect_opt_string(obj, field, errs)
}

pub(super) fn expect_opt_u32(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> Option<u32> {
    match obj.get(field) {
        None => None,
        Some(Value::Number(n)) => n.as_u64().and_then(|u| u32::try_from(u).ok()).or_else(|| {
            errs.push(RefusalReason::InvalidField {
                field: field.into(),
                reason: "must be a non-negative integer".into(),
            });
            None
        }),
        Some(_) => {
            errs.push(RefusalReason::InvalidField {
                field: field.into(),
                reason: "must be a non-negative integer".into(),
            });
            None
        }
    }
}

pub(super) fn expect_opt_string_vec(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> Vec<String> {
    let Some(val) = obj.get(field) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        errs.push(RefusalReason::InvalidField {
            field: field.into(),
            reason: "must be an array of strings".into(),
        });
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        match item.as_str() {
            Some(s) => out.push(s.into()),
            None => errs.push(RefusalReason::InvalidField {
                field: format!("{field}[{i}]"),
                reason: "must be a string".into(),
            }),
        }
    }
    out
}

pub(super) fn expect_opt_string_map(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> BTreeMap<String, String> {
    let Some(val) = obj.get(field) else {
        return BTreeMap::new();
    };
    let Some(map) = val.as_object() else {
        errs.push(RefusalReason::InvalidField {
            field: field.into(),
            reason: "must be an object mapping string -> string".into(),
        });
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (k, v) in map {
        match v.as_str() {
            Some(s) => {
                out.insert(k.clone(), s.into());
            }
            None => errs.push(RefusalReason::InvalidField {
                field: format!("{field}.{k}"),
                reason: "value must be a string".into(),
            }),
        }
    }
    out
}

pub(super) fn expect_opt_ports(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> Vec<u16> {
    let Some(val) = obj.get(field) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        errs.push(RefusalReason::InvalidField {
            field: field.into(),
            reason: "must be an array of integers in 1..=65535".into(),
        });
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        match item.as_u64().and_then(|u| u16::try_from(u).ok()) {
            Some(p) if p > 0 => out.push(p),
            _ => errs.push(RefusalReason::InvalidField {
                field: format!("{field}[{i}]"),
                reason: "port must be an integer in 1..=65535".into(),
            }),
        }
    }
    out
}

pub(super) fn expect_opt_timer(
    obj: &Map<String, Value>,
    errs: &mut Vec<RefusalReason>,
) -> Option<TimerSpec> {
    let Some(val) = obj.get("timer") else {
        return None;
    };
    let Some(map) = val.as_object() else {
        errs.push(RefusalReason::InvalidField {
            field: "timer".into(),
            reason: "must be an object with onCalendar, persistent, randomizedDelaySec".into(),
        });
        return None;
    };
    for &req in TIMER_FIELDS {
        if !map.contains_key(req) {
            errs.push(RefusalReason::MissingField {
                field: format!("timer.{req}"),
            });
        }
    }
    for key in map.keys() {
        if !TIMER_FIELDS.contains(&key.as_str()) {
            errs.push(RefusalReason::UnknownField {
                field: format!("timer.{key}"),
            });
        }
    }
    let on_calendar = match map.get("onCalendar").and_then(Value::as_str) {
        Some(s) => s.into(),
        None => {
            if map.contains_key("onCalendar") {
                errs.push(RefusalReason::InvalidField {
                    field: "timer.onCalendar".into(),
                    reason: "must be a string".into(),
                });
            }
            String::new()
        }
    };
    let persistent = match map.get("persistent").and_then(Value::as_bool) {
        Some(b) => b,
        None => {
            if map.contains_key("persistent") {
                errs.push(RefusalReason::InvalidField {
                    field: "timer.persistent".into(),
                    reason: "must be a boolean".into(),
                });
            }
            false
        }
    };
    let randomized_delay_sec = match map.get("randomizedDelaySec").and_then(Value::as_u64) {
        Some(u) => u,
        None => {
            if map.contains_key("randomizedDelaySec") {
                errs.push(RefusalReason::InvalidField {
                    field: "timer.randomizedDelaySec".into(),
                    reason: "must be a non-negative integer".into(),
                });
            }
            0
        }
    };
    Some(TimerSpec {
        on_calendar,
        persistent,
        randomized_delay_sec,
    })
}

pub(super) fn expect_opt_exec_cmds(
    obj: &Map<String, Value>,
    field: &str,
    errs: &mut Vec<RefusalReason>,
) -> Vec<ExecCommand> {
    let Some(val) = obj.get(field) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        errs.push(RefusalReason::InvalidField {
            field: field.into(),
            reason: "must be an array of {argv, ignoreFailure} objects".into(),
        });
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let Some(map) = item.as_object() else {
            errs.push(RefusalReason::InvalidField {
                field: format!("{field}[{i}]"),
                reason: "must be an object".into(),
            });
            continue;
        };
        for &req in EXEC_CMD_FIELDS {
            if !map.contains_key(req) {
                errs.push(RefusalReason::MissingField {
                    field: format!("{field}[{i}].{req}"),
                });
            }
        }
        for key in map.keys() {
            if !EXEC_CMD_FIELDS.contains(&key.as_str()) {
                errs.push(RefusalReason::UnknownField {
                    field: format!("{field}[{i}].{key}"),
                });
            }
        }
        let argv = expect_opt_string_vec(map, "argv", errs);
        let ignore_failure = match map.get("ignoreFailure").and_then(Value::as_bool) {
            Some(b) => b,
            None => {
                if map.contains_key("ignoreFailure") {
                    errs.push(RefusalReason::InvalidField {
                        field: format!("{field}[{i}].ignoreFailure"),
                        reason: "must be a boolean".into(),
                    });
                }
                false
            }
        };
        out.push(ExecCommand {
            argv,
            ignore_failure,
        });
    }
    out
}
