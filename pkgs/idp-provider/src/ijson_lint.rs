//! RFC 7493 I-JSON lint contract (issue #25187). Oracles:
//! RFC 7493 — §2.1: a message MUST NOT include duplicate
//! member names within an object (consumers disagree on
//! which occurrence wins, so a duplicate is an
//! interoperability defect, not a style nit); §2.2: a
//! message MUST NOT include unpaired UTF-16 surrogates in
//! strings (they cannot be encoded in UTF-8 and corrupt
//! or crash strict receivers); §2.3: numbers outside the
//! IEEE 754 double safe-integer range [-(2^53)+1, 2^53-1]
//! lose integer precision in the many consumers that parse
//! every JSON number as a double, so 64-bit integer IDs and
//! high-precision monetary values must travel as JSON
//! strings, never as bare number literals.
//!
//! The lint evaluates one JSON text (the shape an API
//! schema example or a captured payload takes) and reports
//! every violation in document order. It is deliberately
//! transport-free: a hand-rolled scanner over the text, so
//! duplicate keys — which a `serde_json::Value` parse would
//! silently collapse — stay visible. Malformed input is
//! reported as a finding, never a panic.

/// Largest integer magnitude every IEEE 754 double consumer
/// represents exactly: 2^53 - 1 (RFC 7493 §2.3).
pub const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

/// One way a JSON text fails the I-JSON lint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// An object repeats a member name; carries the name
    /// (after escape decoding, so `"a"` and `"\u0061"`
    /// collide as they should).
    DuplicateKey(String),
    /// A `\uXXXX` escape is a surrogate with no valid pair;
    /// carries the escape exactly as written.
    UnpairedSurrogate(String),
    /// An integer literal's magnitude exceeds
    /// [`MAX_SAFE_INTEGER`]; carries the literal as written.
    UnsafeInteger(String),
    /// The text is not well-formed JSON; carries the byte
    /// offset at which scanning failed.
    MalformedJson(usize),
}

/// One lint finding: where it happened, and what it is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// Byte offset of the offending token in the input.
    pub offset: usize,
    /// The problem found there.
    pub problem: Problem,
}

/// Recursion ceiling so a hostile or corrupt text cannot
/// overflow the stack; deeper nesting is reported as
/// malformed at the ceiling.
const MAX_DEPTH: usize = 128;

struct Scanner<'a> {
    bytes: &'a [u8],
    pos: usize,
    findings: Vec<Finding>,
}

impl<'a> Scanner<'a> {
    fn new(text: &'a str) -> Self {
        Scanner {
            bytes: text.as_bytes(),
            pos: 0,
            findings: Vec::new(),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn fail(&mut self) {
        self.findings.push(Finding {
            offset: self.pos,
            problem: Problem::MalformedJson(self.pos),
        });
    }

    fn value(&mut self, depth: usize) -> Result<(), ()> {
        if depth > MAX_DEPTH {
            self.fail();
            return Err(());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => self.string().map(|_| ()),
            Some(b't') => self.keyword("true"),
            Some(b'f') => self.keyword("false"),
            Some(b'n') => self.keyword("null"),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => {
                self.fail();
                Err(())
            }
        }
    }

    fn keyword(&mut self, word: &str) -> Result<(), ()> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(())
        } else {
            self.fail();
            Err(())
        }
    }

    fn object(&mut self, depth: usize) -> Result<(), ()> {
        self.pos += 1; // '{'
        let mut keys: Vec<String> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(());
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                {
                    self.fail();
                    return Err(());
                };
            }
            let key_offset = self.pos;
            let key = self.string()?;
            if keys.contains(&key) {
                self.findings.push(Finding {
                    offset: key_offset,
                    problem: Problem::DuplicateKey(key.clone()),
                });
            } else {
                keys.push(key);
            }
            self.skip_ws();
            if self.peek() != Some(b':') {
                {
                    self.fail();
                    return Err(());
                };
            }
            self.pos += 1;
            self.value(depth + 1)?;
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(());
                }
                _ => {
                    self.fail();
                    return Err(());
                }
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<(), ()> {
        self.pos += 1; // '['
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(());
        }
        loop {
            self.value(depth + 1)?;
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(());
                }
                _ => {
                    self.fail();
                    return Err(());
                }
            }
        }
    }

    /// Parse a string starting at the opening quote; returns
    /// the decoded contents (surrogate pairs combined,
    /// unpaired surrogates replaced with U+FFFD after being
    /// reported).
    fn string(&mut self) -> Result<String, ()> {
        self.pos += 1; // opening quote
        let mut out = String::new();
        loop {
            let byte = match self.peek() {
                Some(b) => b,
                None => {
                    self.fail();
                    return Err(());
                }
            };
            match byte {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    let escape_offset = self.pos;
                    self.pos += 1;
                    let esc = match self.peek() {
                        Some(b) => b,
                        None => {
                            self.fail();
                            return Err(());
                        }
                    };
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let first = self.hex4()?;
                            if (0xD800..0xDC00).contains(&first) {
                                // High surrogate: only a
                                // following \uDC00..=\uDFFF
                                // escape pairs with it.
                                let pair_start = self.pos;
                                if self.peek() == Some(b'\\')
                                    && self.bytes.get(self.pos + 1) == Some(&b'u')
                                {
                                    self.pos += 2;
                                    let second = self.hex4()?;
                                    if (0xDC00..0xE000).contains(&second) {
                                        let c = 0x1_0000
                                            + (((first as u32 - 0xD800) << 10)
                                                | (second as u32 - 0xDC00));
                                        out.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
                                    } else {
                                        self.report_surrogate(escape_offset, first);
                                        out.push('\u{FFFD}');
                                        // The second escape stands
                                        // on its own; re-scan it as
                                        // a fresh escape would lose
                                        // its own finding, so decode
                                        // it here.
                                        if (0xD800..0xE000).contains(&second) {
                                            self.report_surrogate(pair_start, second);
                                            out.push('\u{FFFD}');
                                        } else {
                                            out.push(
                                                char::from_u32(second as u32).unwrap_or('\u{FFFD}'),
                                            );
                                        }
                                    }
                                } else {
                                    self.report_surrogate(escape_offset, first);
                                    out.push('\u{FFFD}');
                                }
                            } else if (0xDC00..0xE000).contains(&first) {
                                self.report_surrogate(escape_offset, first);
                                out.push('\u{FFFD}');
                            } else {
                                out.push(char::from_u32(first as u32).unwrap_or('\u{FFFD}'));
                            }
                        }
                        _ => {
                            self.fail();
                            return Err(());
                        }
                    }
                }
                0x00..=0x1F => {
                    self.fail();
                    return Err(());
                }
                _ => {
                    // Copy one UTF-8 encoded char verbatim.
                    let start = self.pos;
                    let width = utf8_width(byte);
                    let end = (start + width).min(self.bytes.len());
                    match std::str::from_utf8(&self.bytes[start..end]) {
                        Ok(s) => out.push_str(s),
                        Err(_) => {
                            self.fail();
                            return Err(());
                        }
                    }
                    self.pos = end;
                }
            }
        }
    }

    fn report_surrogate(&mut self, offset: usize, unit: u16) {
        self.findings.push(Finding {
            offset,
            problem: Problem::UnpairedSurrogate(format!("\\u{unit:04X}")),
        });
    }

    fn hex4(&mut self) -> Result<u16, ()> {
        let mut value: u16 = 0;
        for _ in 0..4 {
            let digit = match self.peek() {
                Some(b @ b'0'..=b'9') => (b - b'0') as u16,
                Some(b @ b'a'..=b'f') => (b - b'a' + 10) as u16,
                Some(b @ b'A'..=b'F') => (b - b'A' + 10) as u16,
                _ => {
                    self.fail();
                    return Err(());
                }
            };
            value = value * 16 + digit;
            self.pos += 1;
        }
        Ok(value)
    }

    fn number(&mut self) -> Result<(), ()> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        let mut is_integer = true;
        if self.peek() == Some(b'.') {
            is_integer = false;
            self.pos += 1;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_integer = false;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if self.pos == start || (self.pos == start + 1 && self.bytes[start] == b'-') {
            {
                self.fail();
                return Err(());
            };
        }
        if is_integer {
            let literal = std::str::from_utf8(&self.bytes[start..self.pos])
                .unwrap_or("")
                .to_string();
            let magnitude_exceeds = match literal.parse::<i128>() {
                Ok(v) => v.unsigned_abs() > MAX_SAFE_INTEGER as u128,
                // An integer literal that does not fit an i128
                // is far beyond the safe range by construction.
                Err(_) => true,
            };
            if magnitude_exceeds {
                self.findings.push(Finding {
                    offset: start,
                    problem: Problem::UnsafeInteger(literal),
                });
            }
        }
        Ok(())
    }
}

fn utf8_width(first: u8) -> usize {
    match first {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        _ => 4,
    }
}

/// Evaluate the I-JSON lint over one JSON text. Returns
/// every finding in document order; an empty result means
/// the text satisfies RFC 7493 interoperability. Trailing
/// non-whitespace after the top-level value is malformed.
pub fn evaluate(text: &str) -> Vec<Finding> {
    let mut scanner = Scanner::new(text);
    if scanner.value(0).is_ok() {
        scanner.skip_ws();
        if scanner.pos != scanner.bytes.len() {
            let offset = scanner.pos;
            scanner.findings.push(Finding {
                offset,
                problem: Problem::MalformedJson(offset),
            });
        }
    }
    scanner.findings
}
