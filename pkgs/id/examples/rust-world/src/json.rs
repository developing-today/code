//! Minimal JSON mirroring `RocJson.roc` for Plaza ABI v1 Rust guests
//! (`../roc-world/ABI.md`: `plaza_records`, `plaza_wants`,
//! `plaza_snapshot`, and `plaza_restore` UTF-8 JSON payloads):
//! dependency-free decode/encode with the same contract points the
//! examples rely on — number lexemes are preserved as strings (no
//! implicit float conversion), decode is bounded (at most 65,536 bytes
//! and 64 nested arrays/objects), object `get` returns the FIRST
//! matching key, and encoding validates number lexemes instead of
//! emitting malformed JSON.

pub const MAX_DECODE_BYTES: usize = 65_536;
pub const MAX_OUTPUT_BYTES: usize = 65_536;
pub const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    /// The exact source lexeme, e.g. "-12.50e3".
    Number(String),
    Str(String),
    Array(Vec<Value>),
    /// Insertion-ordered pairs; duplicate keys are preserved.
    Object(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Number(lexeme) => lexeme.parse::<i64>().ok(),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Value::Number(lexeme) => lexeme.parse::<u64>().ok(),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }
}

/// A valid JSON number lexeme: -?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?
/// Inputs longer than [`MAX_DECODE_BYTES`] are rejected.
pub fn valid_number_lexeme(text: &str) -> bool {
    if text.len() > MAX_DECODE_BYTES {
        return false;
    }
    let b = text.as_bytes();
    let mut i = 0;
    if i < b.len() && b[i] == b'-' {
        i += 1;
    }
    if i >= b.len() {
        return false;
    }
    if b[i] == b'0' {
        i += 1;
    } else if b[i].is_ascii_digit() {
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    } else {
        return false;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        if i >= b.len() || !b[i].is_ascii_digit() {
            return false;
        }
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        if i >= b.len() || !b[i].is_ascii_digit() {
            return false;
        }
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    }
    i == b.len()
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\n' | b'\r')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn value(&mut self, depth: usize) -> Result<Value, String> {
        if depth > MAX_DEPTH {
            return Err("json: nesting deeper than 64".into());
        }
        self.ws();
        match self.peek() {
            Some(b'n') => self.literal("null", Value::Null),
            Some(b't') => self.literal("true", Value::Bool(true)),
            Some(b'f') => self.literal("false", Value::Bool(false)),
            Some(b'"') => Ok(Value::Str(self.string()?)),
            Some(b'[') => {
                if depth >= MAX_DEPTH {
                    return Err("json: nesting deeper than 64".into());
                }
                self.pos += 1;
                let mut items = Vec::new();
                self.ws();
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(Value::Array(items));
                        }
                        _ => return Err("json: expected ',' or ']' in array".into()),
                    }
                }
            }
            Some(b'{') => {
                if depth >= MAX_DEPTH {
                    return Err("json: nesting deeper than 64".into());
                }
                self.pos += 1;
                let mut pairs = Vec::new();
                self.ws();
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                    return Ok(Value::Object(pairs));
                }
                loop {
                    self.ws();
                    let key = self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err("json: expected ':' in object".into());
                    }
                    self.pos += 1;
                    let val = self.value(depth + 1)?;
                    pairs.push((key, val));
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => {
                            self.pos += 1;
                            return Ok(Value::Object(pairs));
                        }
                        _ => return Err("json: expected ',' or '}' in object".into()),
                    }
                }
            }
            Some(c) if c == b'-' || c.is_ascii_digit() => {
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && matches!(
                        self.bytes[self.pos],
                        b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                    )
                {
                    self.pos += 1;
                }
                let lexeme = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| "json: bad number")?
                    .to_string();
                if !valid_number_lexeme(&lexeme) {
                    return Err(format!("json: invalid number lexeme {lexeme:?}"));
                }
                Ok(Value::Number(lexeme))
            }
            _ => Err("json: unexpected input".into()),
        }
    }

    fn literal(&mut self, text: &str, value: Value) -> Result<Value, String> {
        if self.bytes[self.pos..].starts_with(text.as_bytes()) {
            self.pos += text.len();
            Ok(value)
        } else {
            Err(format!("json: expected {text}"))
        }
    }

    fn string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err("json: expected string".into());
        }
        self.pos += 1;
        let mut out = String::new();
        loop {
            let c = self.peek().ok_or("json: unterminated string")?;
            self.pos += 1;
            match c {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = self.peek().ok_or("json: bad escape")?;
                    self.pos += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.parse_u16_hex()?;
                            if (0xD800..=0xDBFF).contains(&code) {
                                let next_two = self
                                    .pos
                                    .checked_add(2)
                                    .and_then(|end| self.bytes.get(self.pos..end));
                                if next_two != Some(b"\\u") {
                                    return Err("json: lone high surrogate".into());
                                }
                                self.pos += 2;
                                let low = self.parse_u16_hex()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err("json: invalid low surrogate".into());
                                }
                                let scalar = 0x1_0000
                                    + (((u32::from(code) - 0xD800) << 10)
                                        | (u32::from(low) - 0xDC00));
                                let ch =
                                    char::from_u32(scalar).ok_or("json: invalid surrogate pair")?;
                                out.push(ch);
                            } else if (0xDC00..=0xDFFF).contains(&code) {
                                return Err("json: lone low surrogate".into());
                            } else {
                                let ch = char::from_u32(u32::from(code))
                                    .ok_or("json: bad \\u scalar")?;
                                out.push(ch);
                            }
                        }
                        _ => return Err("json: bad escape".into()),
                    }
                }
                c if c < 0x20 => {
                    return Err("json: unescaped control character in string".into());
                }
                _ => {
                    // Copy the full UTF-8 sequence for this scalar.
                    let start = self.pos - 1;
                    let len = utf8_len(self.bytes[start]);
                    let end = (start + len).min(self.bytes.len());
                    out.push_str(
                        std::str::from_utf8(&self.bytes[start..end])
                            .map_err(|_| "json: invalid utf-8")?,
                    );
                    self.pos = end;
                }
            }
        }
    }

    fn parse_u16_hex(&mut self) -> Result<u16, String> {
        let end = self.pos.checked_add(4).ok_or("json: bad \\u escape")?;
        let hex = self
            .bytes
            .get(self.pos..end)
            .ok_or("json: bad \\u escape")?;
        if !hex.iter().all(u8::is_ascii_hexdigit) {
            return Err("json: bad \\u escape".into());
        }
        let text = std::str::from_utf8(hex).map_err(|_| "json: bad \\u")?;
        let code = u16::from_str_radix(text, 16).map_err(|_| "json: bad \\u escape")?;
        self.pos = end;
        Ok(code)
    }
}

fn utf8_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first >> 5 == 0b110 {
        2
    } else if first >> 4 == 0b1110 {
        3
    } else if first >> 3 == 0b11110 {
        4
    } else {
        1
    }
}

/// Decode with RocJson's bounds: > 65,536 bytes or > 64 nesting is an
/// explicit error, never a partial value.
pub fn decode(text: &str) -> Result<Value, String> {
    if text.len() > MAX_DECODE_BYTES {
        return Err("json: input longer than 65536 bytes".into());
    }
    let mut parser = Parser {
        bytes: text.as_bytes(),
        pos: 0,
    };
    let value = parser.value(0)?;
    parser.ws();
    if parser.pos != parser.bytes.len() {
        return Err("json: trailing input".into());
    }
    Ok(value)
}

/// Encode, validating number lexemes (an invalid one is an error, as in
/// RocJson, rather than malformed output) and enforcing `MAX_OUTPUT_BYTES`
/// and `MAX_DEPTH`.
pub fn encode(value: &Value) -> Result<String, String> {
    let mut out = String::new();
    encode_into(value, &mut out, 0)?;
    Ok(out)
}

fn push_str_bounded(out: &mut String, s: &str) -> Result<(), String> {
    if out.len().saturating_add(s.len()) > MAX_OUTPUT_BYTES {
        return Err("json: output longer than 65536 bytes".into());
    }
    out.push_str(s);
    Ok(())
}

fn push_quoted_bounded(out: &mut String, s: &str) -> Result<(), String> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    push_str_bounded(out, "\"")?;
    for c in s.chars() {
        match c {
            '"' => push_str_bounded(out, "\\\"")?,
            '\\' => push_str_bounded(out, "\\\\")?,
            '\n' => push_str_bounded(out, "\\n")?,
            '\r' => push_str_bounded(out, "\\r")?,
            '\t' => push_str_bounded(out, "\\t")?,
            c if (c as u32) < 0x20 => {
                let code = c as usize;
                let esc = [
                    b'\\',
                    b'u',
                    b'0',
                    b'0',
                    HEX[(code >> 4) & 0xf],
                    HEX[code & 0xf],
                ];
                let esc_str =
                    std::str::from_utf8(&esc).map_err(|_| "json: escape encoding error")?;
                push_str_bounded(out, esc_str)?;
            }
            c => {
                let mut buf = [0_u8; 4];
                push_str_bounded(out, c.encode_utf8(&mut buf))?;
            }
        }
    }
    push_str_bounded(out, "\"")
}

fn encode_into(value: &Value, out: &mut String, depth: usize) -> Result<(), String> {
    match value {
        Value::Null => push_str_bounded(out, "null")?,
        Value::Bool(true) => push_str_bounded(out, "true")?,
        Value::Bool(false) => push_str_bounded(out, "false")?,
        Value::Number(lexeme) => {
            if out.len().saturating_add(lexeme.len()) > MAX_OUTPUT_BYTES {
                return Err("json: output longer than 65536 bytes".into());
            }
            if !valid_number_lexeme(lexeme) {
                return Err(format!("json: invalid number lexeme {lexeme:?}"));
            }
            push_str_bounded(out, lexeme)?;
        }
        Value::Str(s) => push_quoted_bounded(out, s)?,
        Value::Array(items) => {
            if depth >= MAX_DEPTH {
                return Err("json: nesting deeper than 64".into());
            }
            push_str_bounded(out, "[")?;
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    push_str_bounded(out, ",")?;
                }
                encode_into(item, out, depth + 1)?;
            }
            push_str_bounded(out, "]")?;
        }
        Value::Object(pairs) => {
            if depth >= MAX_DEPTH {
                return Err("json: nesting deeper than 64".into());
            }
            push_str_bounded(out, "{")?;
            for (i, (key, val)) in pairs.iter().enumerate() {
                if i > 0 {
                    push_str_bounded(out, ",")?;
                }
                push_quoted_bounded(out, key)?;
                push_str_bounded(out, ":")?;
                encode_into(val, out, depth + 1)?;
            }
            push_str_bounded(out, "}")?;
        }
    }
    Ok(())
}

/// JSON string quoting, byte-compatible with `Screen.json_quote` for the
/// escapes the screen document uses.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_preserves_number_lexemes_and_first_key_wins() {
        let v = decode("{\"a\": -12.50e3, \"a\": 2, \"b\": [true, null, \"x\"]}").unwrap();
        assert_eq!(v.get("a"), Some(&Value::Number("-12.50e3".into())));
        assert_eq!(
            v.get("b").and_then(|b| b.as_array()).map(|a| a.len()),
            Some(3)
        );
        assert_eq!(v.get("missing"), None);
    }

    #[test]
    fn encode_validates_numbers_and_round_trips() {
        let v = decode("{\"count\": 3}").unwrap();
        assert_eq!(encode(&v).unwrap(), "{\"count\":3}");
        assert!(encode(&Value::Number("01".into())).is_err());
        assert!(encode(&Value::Number("1.5e2".into())).is_ok());
        assert_eq!(quote("a\"\\\n"), "\"a\\\"\\\\\\n\"");
    }

    #[test]
    fn decode_bounds_are_explicit_errors() {
        let big = format!("\"{}\"", "x".repeat(MAX_DECODE_BYTES));
        assert!(decode(&big).is_err());
        let deep = "[".repeat(MAX_DEPTH + 2);
        assert!(decode(&deep).is_err());
        assert!(decode("{").is_err());
        assert!(decode("1 2").is_err());
    }

    #[test]
    fn encode_output_bounds_are_explicit_errors() {
        // Oracle: zig-sdk/src/json.zig enforces max_output_bytes = 65536.
        let exact = Value::Str("a".repeat(MAX_OUTPUT_BYTES - 2));
        assert_eq!(encode(&exact).unwrap().len(), MAX_OUTPUT_BYTES);
        let over = Value::Str("a".repeat(MAX_OUTPUT_BYTES - 1));
        assert!(encode(&over).is_err());
        let escaped_exact = Value::Str("\u{0001}".repeat((MAX_OUTPUT_BYTES - 2) / 6));
        assert!(encode(&escaped_exact).unwrap().len() <= MAX_OUTPUT_BYTES);
        let escaped_over = Value::Str("\u{0001}".repeat(MAX_OUTPUT_BYTES));
        assert!(encode(&escaped_over).is_err());
        let big_num_err = encode(&Value::Number("x".repeat(MAX_OUTPUT_BYTES + 1))).unwrap_err();
        assert!(
            big_num_err.contains("longer than 65536"),
            "oversized number lexeme must fail length bound before scan: {big_num_err}"
        );
    }

    #[test]
    fn depth_limit_rejects_empty_containers_on_decode_and_encode() {
        // Oracle (MED-4): 64 nested containers succeed and round-trip; 65
        // nested empty arrays or objects fail on both decode and encode.
        let arr64 = format!("{}{}", "[".repeat(MAX_DEPTH), "]".repeat(MAX_DEPTH));
        let v64 = decode(&arr64).unwrap();
        assert_eq!(encode(&v64).unwrap(), arr64);

        let arr65 = format!("{}{}", "[".repeat(MAX_DEPTH + 1), "]".repeat(MAX_DEPTH + 1));
        assert!(decode(&arr65).is_err());
        let mut deep_arr = Value::Array(vec![]);
        for _ in 0..MAX_DEPTH {
            deep_arr = Value::Array(vec![deep_arr]);
        }
        assert!(encode(&deep_arr).is_err());

        let mut obj64_s = String::new();
        for _ in 0..MAX_DEPTH {
            obj64_s.push_str("{\"a\":");
        }
        obj64_s.push('1');
        for _ in 0..MAX_DEPTH {
            obj64_s.push('}');
        }
        let ov64 = decode(&obj64_s).unwrap();
        assert_eq!(encode(&ov64).unwrap(), obj64_s);

        let mut obj64_empty = String::new();
        for _ in 0..MAX_DEPTH {
            obj64_empty.push_str("{\"a\":");
        }
        obj64_empty.push_str("{}");
        for _ in 0..MAX_DEPTH {
            obj64_empty.push('}');
        }
        assert!(decode(&obj64_empty).is_err());

        let mut deep_obj = Value::Object(vec![]);
        for _ in 0..MAX_DEPTH {
            deep_obj = Value::Object(vec![("a".into(), deep_obj)]);
        }
        assert!(encode(&deep_obj).is_err());
    }

    #[test]
    fn strings_decode_surrogate_pairs_and_reject_lone_surrogates_and_control_bytes() {
        // Oracle (MED-4): RFC 8259 surrogate pairs decode to Unicode scalars;
        // lone surrogates and raw unescaped 0x00..=0x1F bytes are rejected.
        assert_eq!(
            decode(r#""\uD83D\uDE03""#).unwrap(),
            Value::Str("😃".into())
        );
        assert!(decode(r#""\uD800""#).is_err());
        assert!(decode(r#""\uDC00""#).is_err());
        assert!(decode(r#""\uD83D\u0041""#).is_err());
        assert!(decode(r#""\uD83Dx""#).is_err());
        assert!(decode(r#""\u+041""#).is_err());
        assert!(decode(r#""\u-041""#).is_err());
        for ctrl in [0x00_u8, 0x08, 0x09, 0x0a, 0x0d, 0x1f] {
            let s = format!("\"a{}b\"", ctrl as char);
            assert!(decode(&s).is_err(), "control byte 0x{ctrl:02x} must fail");
        }
    }
}
