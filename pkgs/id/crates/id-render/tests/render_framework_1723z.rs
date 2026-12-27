//! Assertion vocabulary completeness, multi-slot parsing, and unknown-token
//! rejection contract tests for `id-render` (Refs #5849, Refs #5855).

use id_render::assertion_vocabulary::{
    ASSERTION_VOCABULARY_VERSION, DIMENSIONS, SPACING_TOKENS, lookup_dimension, parse_assert_slot,
};

#[test]
fn every_declared_dimension_roundtrips_all_tokens_through_parse_assert_slot() -> Result<(), String>
{
    if ASSERTION_VOCABULARY_VERSION != "1" {
        return Err(format!(
            "unexpected assertion vocabulary version: {ASSERTION_VOCABULARY_VERSION}"
        ));
    }
    if DIMENSIONS.is_empty() || SPACING_TOKENS.is_empty() {
        return Err("DIMENSIONS and SPACING_TOKENS must be non-empty".to_owned());
    }

    for dim in DIMENSIONS {
        let found = lookup_dimension(dim.name)
            .ok_or_else(|| format!("lookup_dimension missed {}", dim.name))?;
        if found.name != dim.name {
            return Err(format!("dimension name mismatch for {}", dim.name));
        }
        for tok in dim.tokens {
            let spec = format!("{} {tok}", dim.name);
            let parsed = parse_assert_slot(&spec)
                .map_err(|e| format!("failed to parse `{spec}`: {e:?}"))?;
            if parsed.len() != 1 || parsed[0].dimension != dim.name || parsed[0].token != *tok {
                return Err(format!("parsed assertion mismatch for `{spec}`"));
            }
        }
    }

    if parse_assert_slot("nonexistent-dim bogus").is_ok() {
        return Err("expected unknown dimension/token to be rejected".to_owned());
    }
    Ok(())
}
