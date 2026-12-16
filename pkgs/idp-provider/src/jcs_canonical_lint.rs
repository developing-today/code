//! RFC 8785 JSON Canonicalization Scheme (JCS) lint
//! (issue #25333).
//!
//! Oracles: JCS sorts object keys by their UTF-16 code-unit
//! sequences — NOT by UTF-8 bytes and NOT by Unicode scalar
//! order (the two diverge exactly where surrogate pairs meet
//! BMP characters above U+D7FF). Inputs to a signing or hashing
//! pipeline must fail loudly on duplicate keys, lone surrogates
//! in `\uXXXX` escapes, and the non-JSON literals NaN /
//! Infinity, instead of being canonicalized into a second,
//! different byte stream that verifies against nothing.

/// The policy rules.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JcsRule {
    /// Object keys are not in UTF-16 code-unit order.
    KeysNotInUtf16Order,
    /// The same key appears twice in one object.
    DuplicateKey,
    /// A `\uXXXX` escape names a surrogate that is not part of a
    /// valid high/low pair.
    LoneSurrogate,
    /// A bare NaN / Infinity / -Infinity literal appears.
    NonFiniteLiteral,
}

/// One lint finding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JcsFinding {
    pub rule: JcsRule,
    pub detail: String,
}

/// The UTF-16 code units of a string, in order — the JCS sort key.
#[must_use]
pub fn utf16_units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// True when `a` sorts strictly before `b` under UTF-16
/// code-unit order.
#[must_use]
pub fn utf16_before(a: &str, b: &str) -> bool {
    utf16_units(a) < utf16_units(b)
}

/// Check one object's keys for UTF-16 order and duplicates.
#[must_use]
pub fn check_keys(keys: &[String]) -> Vec<JcsFinding> {
    let mut out = Vec::new();
    for w in keys.windows(2) {
        if w[0] == w[1] {
            out.push(JcsFinding {
                rule: JcsRule::DuplicateKey,
                detail: format!("duplicate key {:?}", w[0]),
            });
        } else if !utf16_before(&w[0], &w[1]) {
            // Not a duplicate but also not ascending: either out
            // of order, or a duplicate further along the run.
            out.push(JcsFinding {
                rule: JcsRule::KeysNotInUtf16Order,
                detail: format!("key {:?} does not precede {:?} in UTF-16 order", w[0], w[1]),
            });
        }
    }
    // Duplicates that are not adjacent after a mis-ordered run.
    let mut sorted: Vec<&String> = keys.iter().collect();
    sorted.sort();
    for w in sorted.windows(2) {
        if w[0] == w[1]
            && !out
                .iter()
                .any(|f| f.rule == JcsRule::DuplicateKey && f.detail.contains(w[0].as_str()))
        {
            out.push(JcsFinding {
                rule: JcsRule::DuplicateKey,
                detail: format!("duplicate key {:?}", w[0]),
            });
        }
    }
    out
}

/// Scan raw JSON text for lone-surrogate escapes and non-finite
/// literals. String contents are walked escape-aware so a
/// `\\u` sequence in the source is what gets judged.
#[must_use]
pub fn scan_json_text(text: &str) -> Vec<JcsFinding> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        if in_string {
            match bytes[i] {
                b'\\' if i + 1 < bytes.len() && bytes[i + 1] == b'u' => {
                    let hex = |j: usize| -> Option<u16> {
                        let s = text.get(j..j + 4)?;
                        u16::from_str_radix(s, 16).ok()
                    };
                    match hex(i + 2) {
                        Some(u) if (0xD800..0xDC00).contains(&u) => {
                            // High surrogate: needs \uDC00..DFFF next.
                            let paired = bytes.get(i + 6) == Some(&b'\\')
                                && bytes.get(i + 7) == Some(&b'u')
                                && hex(i + 8).is_some_and(|lo| (0xDC00..0xE000).contains(&lo));
                            if !paired {
                                out.push(JcsFinding {
                                    rule: JcsRule::LoneSurrogate,
                                    detail: format!("lone high surrogate \\u{u:04X} at byte {i}"),
                                });
                            } else {
                                i += 12;
                                continue;
                            }
                            i += 6;
                            continue;
                        }
                        Some(u) if (0xDC00..0xE000).contains(&u) => {
                            out.push(JcsFinding {
                                rule: JcsRule::LoneSurrogate,
                                detail: format!("lone low surrogate \\u{u:04X} at byte {i}"),
                            });
                            i += 6;
                            continue;
                        }
                        Some(_) => {
                            i += 6;
                            continue;
                        }
                        None => {
                            i += 2;
                            continue;
                        }
                    }
                }
                b'\\' => {
                    i += 2;
                    continue;
                }
                b'"' => in_string = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        match bytes[i] {
            b'"' => in_string = true,
            b'N' if text[i..].starts_with("NaN") => {
                out.push(JcsFinding {
                    rule: JcsRule::NonFiniteLiteral,
                    detail: format!("NaN literal at byte {i}"),
                });
                i += 3;
                continue;
            }
            b'I' if text[i..].starts_with("Infinity") => {
                out.push(JcsFinding {
                    rule: JcsRule::NonFiniteLiteral,
                    detail: format!("Infinity literal at byte {i}"),
                });
                i += 8;
                continue;
            }
            b'-' if text[i..].starts_with("-Infinity") => {
                out.push(JcsFinding {
                    rule: JcsRule::NonFiniteLiteral,
                    detail: format!("-Infinity literal at byte {i}"),
                });
                i += 9;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}
