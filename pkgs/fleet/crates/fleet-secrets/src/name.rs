use super::SecretError;

/// Names become URL path segments (`GET /secret/<name>`); validate
/// before any source sees them.
pub fn validate_name(name: &str) -> Result<(), SecretError> {
    // A name is interpolated raw as one path segment, so the encoded
    // and dot-segment spellings of the refused characters are refused
    // too (issue #5469): a percent sign introduces every percent-encoded
    // spelling (an encoded slash decodes to a separator, an encoded
    // dot pair decodes to a dot segment), and a name that is exactly a
    // dot segment is removed by path normalization — the request would
    // no longer name a secret under the secret prefix at all.
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.chars().any(|c| {
            c == '/' || c == '?' || c == '#' || c == '%' || c.is_whitespace() || c.is_control()
        })
    {
        return Err(SecretError::InvalidName(name.to_string()));
    }
    Ok(())
}
