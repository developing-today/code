//! Typed literal values carried by the query object.

use serde::{Deserialize, Serialize};

use crate::refusal::{Feature, Refusal};

/// A literal value in a filter leaf or a keyset cursor.
///
/// Values are data, never PostgREST text: the translator serializes them
/// at translation time (design §3.1). Integers are carried as `i64` and
/// serialized from the integer itself, never through `f64`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Value {
    /// SQL `NULL`. Only expressible through the `is.null` operator; a
    /// comparison against `Null` is refused (see crate docs).
    Null,
    /// A boolean literal.
    Bool(bool),
    /// A 64-bit integer literal.
    Int(i64),
    /// A 64-bit float literal. Non-finite values are refused at
    /// translation time.
    Float(f64),
    /// A text literal.
    Text(String),
    /// A list of literals; only valid as the value of an `in` filter.
    List(Vec<Value>),
}

impl Value {
    /// Serialize a scalar literal to its PostgREST filter text.
    ///
    /// `Null` and `List` have no scalar literal form and are refused as
    /// `field_unsupported`; a non-finite float is refused the same way
    /// (it has no Postgres literal the adapter may send).
    pub(crate) fn literal(&self) -> Result<String, Refusal> {
        match self {
            Value::Bool(b) => Ok(b.to_string()),
            Value::Int(i) => Ok(i.to_string()),
            Value::Float(f) => {
                if f.is_finite() {
                    Ok(f.to_string())
                } else {
                    Err(Refusal::shape(Feature::FieldUnsupported))
                }
            }
            Value::Text(s) => Ok(s.clone()),
            Value::Null | Value::List(_) => Err(Refusal::shape(Feature::FieldUnsupported)),
        }
    }

    /// Quote a serialized literal for use inside a PostgREST list
    /// context — an `in.(...)` list or the adapter-generated keyset
    /// `or=(...)` expression — where commas and parentheses are syntax.
    /// Values containing a comma, parenthesis, double quote, or
    /// whitespace are double-quoted with backslash escapes, per
    /// PostgREST's quoting rules.
    pub(crate) fn quoted_literal(&self) -> Result<String, Refusal> {
        let raw = self.literal()?;
        if raw.is_empty()
            || raw
                .chars()
                .any(|c| c == ',' || c == '(' || c == ')' || c == '"' || c.is_whitespace())
        {
            Ok(format!(
                "\"{}\"",
                raw.replace('\\', "\\\\").replace('"', "\\\"")
            ))
        } else {
            Ok(raw)
        }
    }
}

impl Value {
    /// Returns the stable lowercase variant kind name for diagnostics and
    /// query-plan observability.
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "bool",
            Self::Int(_) => "int",
            Self::Float(_) => "float",
            Self::Text(_) => "text",
            Self::List(_) => "list",
        }
    }

    /// Returns `true` when this value is [`Value::Null`].
    #[must_use]
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// Returns `true` when this value is [`Value::List`].
    #[must_use]
    pub const fn is_list(&self) -> bool {
        matches!(self, Self::List(_))
    }

    /// Returns `true` for scalar variants (`Bool`, `Int`, `Float`, `Text`)
    /// that can appear outside `is.null` and `in.(...)` contexts.
    #[must_use]
    pub const fn is_scalar(&self) -> bool {
        !matches!(self, Self::Null | Self::List(_))
    }

    /// Returns `true` for scalar values that have a valid PostgREST literal
    /// representation (excluding non-finite floats, `Null`, and `List`).
    #[must_use]
    pub fn is_finite_scalar(&self) -> bool {
        match self {
            Self::Bool(_) | Self::Int(_) | Self::Text(_) => true,
            Self::Float(f) => f.is_finite(),
            Self::Null | Self::List(_) => false,
        }
    }

    /// Returns the number of elements when this value is [`Value::List`], or
    /// `None` otherwise.
    #[must_use]
    pub fn list_len(&self) -> Option<usize> {
        match self {
            Self::List(items) => Some(items.len()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_kind_and_scalar_predicates_match_variants() {
        assert_eq!(Value::Null.kind_name(), "null");
        assert!(Value::Null.is_null());
        assert!(!Value::Null.is_scalar());
        assert!(!Value::Null.is_finite_scalar());
        assert_eq!(Value::Null.list_len(), None);

        assert_eq!(Value::Bool(true).kind_name(), "bool");
        assert!(Value::Bool(true).is_scalar());
        assert!(Value::Bool(true).is_finite_scalar());

        assert_eq!(Value::Int(42).kind_name(), "int");
        assert!(Value::Int(42).is_finite_scalar());

        let finite = Value::Float(3.5);
        let nan = Value::Float(f64::NAN);
        let inf = Value::Float(f64::INFINITY);
        assert_eq!(finite.kind_name(), "float");
        assert!(finite.is_finite_scalar());
        assert!(nan.is_scalar());
        assert!(!nan.is_finite_scalar());
        assert!(!inf.is_finite_scalar());

        let text = Value::Text("hello".to_owned());
        assert_eq!(text.kind_name(), "text");
        assert!(text.is_finite_scalar());

        let list = Value::List(vec![Value::Int(1), Value::Int(2)]);
        assert_eq!(list.kind_name(), "list");
        assert!(list.is_list());
        assert!(!list.is_scalar());
        assert!(!list.is_finite_scalar());
        assert_eq!(list.list_len(), Some(2));
    }

    #[test]
    fn literal_and_quoted_literal_handle_escaping_and_refusals() {
        assert_eq!(Value::Bool(false).literal(), Ok("false".to_owned()));
        assert_eq!(Value::Int(-7).literal(), Ok("-7".to_owned()));
        assert_eq!(
            Value::Text("plain".to_owned()).quoted_literal(),
            Ok("plain".to_owned())
        );
        assert_eq!(
            Value::Text(String::new()).quoted_literal(),
            Ok("\"\"".to_owned())
        );
        assert_eq!(
            Value::Text("a,b".to_owned()).quoted_literal(),
            Ok("\"a,b\"".to_owned())
        );
        assert_eq!(
            Value::Text("a\"b\\c".to_owned()).quoted_literal(),
            Ok("\"a\\\"b\\\\c\"".to_owned())
        );
        assert_eq!(
            Value::Null.literal(),
            Err(Refusal::shape(Feature::FieldUnsupported))
        );
        assert_eq!(
            Value::Float(f64::NAN).literal(),
            Err(Refusal::shape(Feature::FieldUnsupported))
        );
        assert_eq!(
            Value::List(vec![]).literal(),
            Err(Refusal::shape(Feature::FieldUnsupported))
        );
    }
}
