//! Pure v1 schema lenses for reversible top-level JSON field renames.
//! This does not select a schema, verify signatures, or write graph records.

use serde_json::Value;

const MAX_FIELD_BYTES: usize = 128;
const RENAME_DOMAIN: &[u8] = b"id.schema-lens.rename.v1\0";

/// Refusal from a top-level rename declaration or projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameError {
    /// A field name is empty, too long, or contains controls.
    InvalidField,
    /// Both sides name the same field.
    IdenticalFields,
    /// A root JSON object is required.
    NotAnObject,
    /// The field for this direction does not exist.
    MissingSource,
    /// Applying the lens would overwrite an existing field.
    DestinationExists,
}

/// A reversible top-level field rename. Field identities are exact UTF-8.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameLens {
    old: String,
    new: String,
}

impl RenameLens {
    /// # Errors
    /// Refuses invalid names and identical source and destination.
    pub fn new(old: &str, new: &str) -> Result<Self, RenameError> {
        if !valid_field(old) || !valid_field(new) {
            return Err(RenameError::InvalidField);
        }
        if old == new {
            return Err(RenameError::IdenticalFields);
        }
        Ok(Self { old: old.to_owned(), new: new.to_owned() })
    }

    /// Ordered BLAKE3 identity of the declaration, not its input.
    #[must_use]
    pub fn lens_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(RENAME_DOMAIN);
        for field in [&self.old, &self.new] {
            hasher.update(&(field.len() as u64).to_be_bytes());
            hasher.update(field.as_bytes());
        }
        *hasher.finalize().as_bytes()
    }

    /// Read an old object as the new shape without touching its source bytes.
    ///
    /// # Errors
    /// Refuses non-objects, missing source fields and collisions.
    pub fn project(&self, input: &Value) -> Result<Value, RenameError> {
        rename(input, &self.old, &self.new)
    }

    /// Apply a projected edit back into the old shape without writing it.
    ///
    /// # Errors
    /// Refuses non-objects, missing source fields and collisions.
    pub fn reverse(&self, input: &Value) -> Result<Value, RenameError> {
        rename(input, &self.new, &self.old)
    }
}

fn valid_field(field: &str) -> bool {
    !field.is_empty() && field.len() <= MAX_FIELD_BYTES && !field.chars().any(char::is_control)
}

fn rename(input: &Value, from: &str, to: &str) -> Result<Value, RenameError> {
    let fields = input.as_object().ok_or(RenameError::NotAnObject)?;
    if !fields.contains_key(from) {
        return Err(RenameError::MissingSource);
    }
    if fields.contains_key(to) {
        return Err(RenameError::DestinationExists);
    }
    let mut output = fields.clone();
    let field = output.remove(from).ok_or(RenameError::MissingSource)?;
    output.insert(to.to_owned(), field);
    Ok(Value::Object(output))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn projections_round_trip_opaque_fields_and_keep_source_bytes() {
        let wire = br#"{ "title": [null, {"x":true}], "revision": 7, "unknown": {"title":"nested"} }"#;
        let original: Value = serde_json::from_slice(wire).unwrap();
        let lens = RenameLens::new("title", "heading").unwrap();
        let projected = lens.project(&original).unwrap();
        assert_eq!(projected, json!({"heading":[null, {"x":true}], "revision":7, "unknown":{"title":"nested"}}));
        assert_eq!(lens.reverse(&projected), Ok(original.clone()));
        assert_eq!(original, serde_json::from_slice::<Value>(wire).unwrap());
        assert!(original.get("heading").is_none());
    }

    #[test]
    fn projected_edit_reverses_without_discarding_unknown_fields() {
        let lens = RenameLens::new("名前", "title").unwrap();
        let original = json!({"名前":"Old text","local":{"unrelated":true}});
        let mut view = lens.project(&original).unwrap();
        view["title"] = json!("Edited text");
        assert_eq!(lens.reverse(&view), Ok(json!({"名前":"Edited text","local":{"unrelated":true}})));
        assert_eq!(original["名前"], "Old text");
    }

    #[test]
    fn collisions_and_missing_sources_are_refused_on_both_sides() {
        let lens = RenameLens::new("old", "new").unwrap();
        let both = json!({"old":null, "new":null});
        assert_eq!(lens.project(&both), Err(RenameError::DestinationExists));
        assert_eq!(lens.reverse(&both), Err(RenameError::DestinationExists));
        assert_eq!(both, json!({"old":null, "new":null}));
        assert_eq!(lens.project(&json!({"other":1})), Err(RenameError::MissingSource));
        assert_eq!(lens.reverse(&json!({"old":1})), Err(RenameError::MissingSource));
        assert_eq!(lens.project(&json!([])), Err(RenameError::NotAnObject));
    }

    #[test]
    fn hash_is_stable_and_distinguishes_order_and_field_framing() {
        let hash = RenameLens::new("a", "bc").unwrap().lens_hash();
        assert_eq!(hash, RenameLens::new("a", "bc").unwrap().lens_hash());
        assert_ne!(hash, RenameLens::new("bc", "a").unwrap().lens_hash());
        assert_ne!(hash, RenameLens::new("ab", "c").unwrap().lens_hash());
    }

    #[test]
    fn field_length_is_a_utf8_byte_budget() {
        assert!(RenameLens::new(&"é".repeat(64), "x").is_ok());
        assert_eq!(RenameLens::new(&"é".repeat(65), "x"), Err(RenameError::InvalidField));
        assert_eq!(RenameLens::new("", "x"), Err(RenameError::InvalidField));
        assert_eq!(RenameLens::new("line\nbreak", "x"), Err(RenameError::InvalidField));
        assert_eq!(RenameLens::new("x", "x"), Err(RenameError::IdenticalFields));
    }
}
