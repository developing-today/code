#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_format::resolve_context;
use id_core::id_uri_parse::UriParseError;

#[test]
fn resolve_context_requires_exact_match_between_valid_aliases() {
    assert_eq!(resolve_context("local", "local"), Ok("local"));
    assert_eq!(
        resolve_context("node-1.org", "node-1.org"),
        Ok("node-1.org")
    );

    assert_eq!(
        resolve_context("remote", "local"),
        Err(UriParseError::ResolverContextMismatch)
    );
    assert_eq!(
        resolve_context("INVALID", "local"),
        Err(UriParseError::InvalidResolverAlias)
    );
    assert_eq!(
        resolve_context("local", "INVALID"),
        Err(UriParseError::InvalidResolverAlias)
    );
}
