//! Best-effort text extraction from PDF bytes for `/api/docs/parse`:
//! literal strings inside the text operators of each content stream.

const fn is_pdf_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | 0)
}

const fn is_pdf_delim(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

/// Parse a PDF literal string at `bytes[start] == b'('` with balanced parens & escapes.
fn parse_pdf_literal_string(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    if bytes.get(start) != Some(&b'(') {
        return None;
    }
    let (mut i, mut depth, mut out) = (start + 1, 1usize, String::new());
    while let Some(&b) = bytes.get(i) {
        i += 1;
        match b {
            b'\\' => match bytes.get(i).copied() {
                Some(b'\r') => i += 1 + usize::from(bytes.get(i + 1) == Some(&b'\n')),
                Some(b'\n') => i += 1,
                Some(d @ b'0'..=b'7') => {
                    let mut val = d - b'0';
                    i += 1;
                    for _ in 0..2 {
                        let Some(&nd @ b'0'..=b'7') = bytes.get(i) else {
                            break;
                        };
                        val = val.wrapping_mul(8).wrapping_add(nd - b'0');
                        i += 1;
                    }
                    out.push(char::from(val));
                }
                Some(esc) => {
                    i += 1;
                    out.push(match esc {
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'b' => '\x08',
                        b'f' => '\x0c',
                        other => char::from(other),
                    });
                }
                None => break,
            },
            b'(' => {
                depth += 1;
                out.push('(');
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((out, i));
                }
                out.push(')');
            }
            other => out.push(char::from(other)),
        }
    }
    None
}

/// Extract text runs shown by `(...) Tj`, `[...] TJ`, `'`, and `"` in one PDF stream.
fn extract_pdf_stream_texts(stream: &[u8], out: &mut Vec<String>) {
    let (mut i, mut in_array, mut arr_buf) = (0usize, false, String::new());
    let (mut lit_pending, mut arr_pending): (Option<String>, Option<String>) = (None, None);
    while let Some(&b) = stream.get(i) {
        if is_pdf_ws(b) {
            i += 1;
        } else if b == b'%' {
            while stream.get(i).is_some_and(|&c| !matches!(c, b'\n' | b'\r')) {
                i += 1;
            }
        } else if b == b'(' {
            let Some((lit, next)) = parse_pdf_literal_string(stream, i) else {
                break;
            };
            if in_array {
                arr_buf.push_str(&lit);
            } else {
                (lit_pending, arr_pending) = (Some(lit), None);
            }
            i = next;
        } else if b == b'[' && !in_array {
            (in_array, lit_pending, arr_pending, i) = (true, None, None, i + 1);
            arr_buf.clear();
        } else if b == b']' && in_array {
            (in_array, arr_pending, i) = (false, Some(std::mem::take(&mut arr_buf)), i + 1);
        } else if matches!(b, b'\'' | b'"') && !in_array {
            if let Some(s) = lit_pending.take().filter(|s| !s.is_empty()) {
                out.push(s);
            }
            (arr_pending, i) = (None, i + 1);
        } else if is_pdf_delim(b) {
            i += 1;
            if b == b'/' {
                while stream
                    .get(i)
                    .is_some_and(|&c| !is_pdf_ws(c) && !is_pdf_delim(c))
                {
                    i += 1;
                }
            }
            if !in_array {
                (lit_pending, arr_pending) = (None, None);
            }
        } else {
            let start = i;
            while stream
                .get(i)
                .is_some_and(|&c| !is_pdf_ws(c) && !is_pdf_delim(c))
            {
                i += 1;
            }
            if !in_array {
                let shown = match stream.get(start..i) {
                    Some(b"Tj") => lit_pending.take(),
                    Some(b"TJ") => arr_pending.take(),
                    _ => None,
                };
                if let Some(s) = shown.filter(|s| !s.is_empty()) {
                    out.push(s);
                }
                (lit_pending, arr_pending) = (None, None);
            }
        }
    }
}

/// Scan uncompressed `stream ... endstream` sections of a PDF and extract text runs.
pub(super) fn extract_pdf_text(raw: &[u8]) -> Vec<String> {
    let (mut extracted, mut cursor) = (Vec::new(), 0usize);
    while let Some(rel) = raw
        .get(cursor..)
        .and_then(|r| r.windows(6).position(|w| w == b"stream"))
    {
        let (pos, after_kw) = (cursor + rel, cursor + rel + 6);
        let boundary_ok = pos == 0 || raw.get(pos - 1).is_some_and(|&p| is_pdf_ws(p) || p == b'>');
        let skip_eol = match raw.get(after_kw..after_kw + 2) {
            Some(b"\r\n") => 2,
            _ if matches!(raw.get(after_kw), Some(b'\n' | b'\r')) => 1,
            _ => 0,
        };
        if !boundary_ok || skip_eol == 0 {
            cursor = after_kw;
            continue;
        }
        let start = after_kw + skip_eol;
        let Some(end_rel) = raw
            .get(start..)
            .and_then(|t| t.windows(9).position(|w| w == b"endstream"))
        else {
            break;
        };
        if let Some(slice) = raw.get(start..start + end_rel) {
            extract_pdf_stream_texts(slice, &mut extracted);
        }
        cursor = start + end_rel + 9;
    }
    extracted
}
