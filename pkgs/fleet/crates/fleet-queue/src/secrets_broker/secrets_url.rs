/// The `prefix` query parameter of a `GET /secrets` target (#10358
/// D6): `Ok(None)` when absent, `Err` when present but empty. Only
/// `%XX` decodes, as in a path segment.
pub(super) fn secrets_list_prefix(url: &str) -> Result<Option<String>, &'static str> {
    secrets_list_param(url, "prefix", "empty prefix")
}

/// The `project` query parameter of a `GET /secrets` target (#10358
/// S3): `Ok(None)` when absent, `Err` when present but empty.
pub(super) fn secrets_list_project(url: &str) -> Result<Option<String>, &'static str> {
    secrets_list_param(url, "project", "empty project")
}

/// One named query parameter of a request target: the first
/// occurrence wins; `%XX` decodes, as in a path segment.
pub(super) fn secrets_list_param(
    url: &str,
    param: &str,
    empty_error: &'static str,
) -> Result<Option<String>, &'static str> {
    let Some((_, query)) = url.split_once('?') else {
        return Ok(None);
    };
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if key == param {
            let decoded = url_decode(value);
            if decoded.is_empty() {
                return Err(empty_error);
            }
            return Ok(Some(decoded));
        }
    }
    Ok(None)
}

pub(super) fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        // A path segment is not a form query: '+' is a literal plus
        // here (RFC 3986), never a space. Only %XX decodes (issue #5584).
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}
