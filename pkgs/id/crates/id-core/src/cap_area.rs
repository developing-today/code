//! Meadowcap-style 3D capability areas (slice 1 of #21527).
//!
//! A capability in the Meadowcap family is attenuated by an *area*: the
//! intersection of three independent restrictions —
//!
//! 1. a **namespace** (which communal/owned space the capability speaks
//!    for),
//! 2. a **path prefix** inside that namespace, and
//! 3. a **time range** during which the capability is valid.
//!
//! This slice is the pure, I/O-free core of that model: [`Area`] with
//! containment ([`Area::contains`]), point membership
//! ([`Area::includes`]) and intersection ([`Area::intersect`]). The
//! algebra is the one `IdCapChain` v2 attenuation needs: a delegated
//! capability's area must be contained in its parent's, and the area a
//! chain actually grants is the intersection of every link's area — an
//! empty intersection grants nothing. This module provides the canonical
//! `id-willow/v1` Area value; wiring it into `graph::delegation` scopes
//! remains later work on #21527. The oracle for the semantics here is the
//! Meadowcap area model (namespace × path × time, component-wise).
//!
//! Time bounds are seconds since the Unix epoch. A range is
//! start-inclusive and end-exclusive; either bound may be open.

use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};

/// Willow profile carrying this value.
pub const AREA_PROFILE: &str = "id-willow/v1";
const AREA_KIND: &str = "area";

/// One point in the 3D area space: a path inside a namespace at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaPoint {
    /// Namespace the point lives in.
    pub namespace: String,
    /// Path components, root first (`[]` is the namespace root).
    pub path: Vec<String>,
    /// Seconds since the Unix epoch.
    pub time: i64,
}

/// A start-inclusive, end-exclusive time range with optional open ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimeRange {
    /// Inclusive lower bound; `None` is unbounded below.
    pub start: Option<i64>,
    /// Exclusive upper bound; `None` is unbounded above.
    pub end: Option<i64>,
}

/// Why a canonical Area value could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AreaError {
    /// The byte string is not canonical CBOR.
    Cbor(CborError),
    /// The canonical value does not have the Area profile's shape.
    Malformed(&'static str),
}

impl std::fmt::Display for AreaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cbor(error) => write!(f, "Area CBOR: {error}"),
            Self::Malformed(problem) => write!(f, "malformed Area: {problem}"),
        }
    }
}

impl std::error::Error for AreaError {}

impl From<CborError> for AreaError {
    fn from(error: CborError) -> Self {
        Self::Cbor(error)
    }
}

impl TimeRange {
    /// The range covering all time.
    #[must_use]
    pub const fn all() -> Self {
        Self {
            start: None,
            end: None,
        }
    }

    /// Whether `time` falls in the range.
    #[must_use]
    pub const fn contains(&self, time: i64) -> bool {
        (match self.start {
            Some(start) => time >= start,
            None => true,
        }) && (match self.end {
            Some(end) => time < end,
            None => true,
        })
    }

    /// Whether `self` fully contains `other`.
    #[must_use]
    pub const fn covers(&self, other: &Self) -> bool {
        let start_ok = match (self.start, other.start) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(a), Some(b)) => a <= b,
        };
        let end_ok = match (self.end, other.end) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(a), Some(b)) => a >= b,
        };
        start_ok && end_ok
    }

    /// The overlap of two ranges, or `None` when they are disjoint
    /// (including merely touching: `[0, 10)` and `[10, 20)` share no
    /// instant because the end is exclusive).
    #[must_use]
    pub const fn intersect(&self, other: &Self) -> Option<Self> {
        let start = match (self.start, other.start) {
            (Some(a), Some(b)) => Some(if a > b { a } else { b }),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let end = match (self.end, other.end) {
            (Some(a), Some(b)) => Some(if a < b { a } else { b }),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        if let (Some(s), Some(e)) = (start, end)
            && s >= e
        {
            return None;
        }
        Some(Self { start, end })
    }
}

/// A 3D capability area: one namespace, one path prefix, one time range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Area {
    /// The namespace this area speaks for.
    pub namespace: String,
    /// Path prefix, root first; every path under it is in the area.
    pub path_prefix: Vec<String>,
    /// When the area is in force.
    pub time: TimeRange,
}

impl Area {
    /// The whole of one namespace, for all time.
    #[must_use]
    pub fn whole_namespace(namespace: impl Into<String>) -> Self {
        Self {
            namespace: namespace.into(),
            path_prefix: Vec::new(),
            time: TimeRange::all(),
        }
    }

    /// Encode this Area as the canonical `[profile, kind, namespace, path, start, end]` value.
    ///
    /// Each path segment remains a distinct CBOR text item. Time bounds
    /// use CBOR integers (or `null` for an open end), preserving negative
    /// Unix timestamps without a lossy cast.
    // In the guarded arm the cast is sign-safe by construction: the
    // match guard has already proven `value >= 0`, and the closure has
    // no error channel to express a checked conversion through.
    #[allow(clippy::cast_sign_loss)] // guarded non-negative - see #30152
    pub fn to_canonical_bytes(&self) -> Result<Vec<u8>, CborError> {
        let bound = |value: Option<i64>| match value {
            Some(value) if value >= 0 => Value::UInt(value as u64),
            Some(value) => Value::Int(value),
            None => Value::Null,
        };
        encode_canonical(&Value::Array(vec![
            Value::Text(AREA_PROFILE.to_owned()),
            Value::Text(AREA_KIND.to_owned()),
            Value::Text(self.namespace.clone()),
            Value::Array(self.path_prefix.iter().cloned().map(Value::Text).collect()),
            bound(self.time.start),
            bound(self.time.end),
        ]))
    }

    /// Decode a canonical Area value, rejecting unknown profiles and shapes.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, AreaError> {
        let Value::Array(items) = decode_canonical(bytes)? else {
            return Err(AreaError::Malformed("expected array"));
        };
        let [profile, kind, namespace, path, start, end] = items.as_slice() else {
            return Err(AreaError::Malformed("expected six fields"));
        };
        if profile != &Value::Text(AREA_PROFILE.to_owned()) {
            return Err(AreaError::Malformed("unknown profile"));
        }
        if kind != &Value::Text(AREA_KIND.to_owned()) {
            return Err(AreaError::Malformed("unknown value kind"));
        }
        let Value::Text(namespace) = namespace else {
            return Err(AreaError::Malformed("namespace must be text"));
        };
        let Value::Array(path) = path else {
            return Err(AreaError::Malformed("path must be an array"));
        };
        let path_prefix = path
            .iter()
            .map(|segment| match segment {
                Value::Text(segment) => Ok(segment.clone()),
                _ => Err(AreaError::Malformed("path segment must be text")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            namespace: namespace.clone(),
            path_prefix,
            time: TimeRange {
                start: decode_bound(start)?,
                end: decode_bound(end)?,
            },
        })
    }

    /// Whether `point` lies inside the area on all three axes.
    // The length guard compares `point.path` against `self.path_prefix`
    // on purpose: this is a prefix test, and the slice comparison below
    // pins the exact prefix. (The struct has no `path` field to confuse
    // it with.)
    #[allow(clippy::suspicious_operation_groupings)]
    #[must_use]
    pub fn includes(&self, point: &AreaPoint) -> bool {
        self.namespace == point.namespace
            && point.path.len() >= self.path_prefix.len()
            && point.path[..self.path_prefix.len()] == self.path_prefix[..]
            && self.time.contains(point.time)
    }

    /// Whether `self` fully contains `other`: same namespace, a path
    /// prefix that is a prefix of `other`'s, and a time range covering
    /// `other`'s. This is the attenuation check — a delegation may only
    /// ever narrow the area it was given.
    #[must_use]
    pub fn contains(&self, other: &Self) -> bool {
        self.namespace == other.namespace
            && other.path_prefix.len() >= self.path_prefix.len()
            && other.path_prefix[..self.path_prefix.len()] == self.path_prefix[..]
            && self.time.covers(&other.time)
    }

    /// The area common to both, or `None` when they share no point:
    /// different namespaces, incomparable path prefixes, or disjoint
    /// time ranges.
    #[must_use]
    pub fn intersect(&self, other: &Self) -> Option<Self> {
        if self.namespace != other.namespace {
            return None;
        }
        let path_prefix = if other.path_prefix.len() >= self.path_prefix.len()
            && other.path_prefix[..self.path_prefix.len()] == self.path_prefix[..]
        {
            other.path_prefix.clone()
        } else if self.path_prefix.len() > other.path_prefix.len()
            && self.path_prefix[..other.path_prefix.len()] == other.path_prefix[..]
        {
            self.path_prefix.clone()
        } else {
            return None;
        };
        let time = self.time.intersect(&other.time)?;
        Some(Self {
            namespace: self.namespace.clone(),
            path_prefix,
            time,
        })
    }
}

fn decode_bound(value: &Value) -> Result<Option<i64>, AreaError> {
    match value {
        Value::Null => Ok(None),
        Value::UInt(value) => i64::try_from(*value)
            .map(Some)
            .map_err(|_error| AreaError::Malformed("time bound exceeds i64")),
        Value::Int(value) => Ok(Some(*value)),
        _ => Err(AreaError::Malformed(
            "time bound must be an integer or null",
        )),
    }
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "invalid test fixtures or unexpected variants must fail the test"
)]
mod tests {
    use super::{Area, AreaPoint, TimeRange};
    use proptest::prelude::*;

    /// Oracle: the ID canonical-CBOR profile plus the Area value itself.
    #[test]
    fn canonical_bytes_round_trip_area_without_changing_its_meaning() {
        use crate::canonical_cbor::{Value, decode_canonical};

        let expected = area("home", &["docs", "notes"], Some(-5), Some(200));
        let encoded = expected.to_canonical_bytes().unwrap();
        let expected_wire = Value::Array(vec![
            Value::Text("id-willow/v1".to_owned()),
            Value::Text("area".to_owned()),
            Value::Text("home".to_owned()),
            Value::Array(vec![
                Value::Text("docs".to_owned()),
                Value::Text("notes".to_owned()),
            ]),
            Value::Int(-5),
            Value::UInt(200),
        ]);
        assert_eq!(decode_canonical(&encoded).unwrap(), expected_wire);
        let decoded = Area::from_canonical_bytes(&encoded).unwrap();
        assert_eq!(decoded, expected);
        assert_eq!(decoded.to_canonical_bytes().unwrap(), encoded);
    }

    /// Oracle: the id-willow/v1 profile rejects a mismatched profile marker.
    #[test]
    fn canonical_decoder_rejects_a_different_area_profile() {
        use crate::canonical_cbor::{Value, encode_canonical};

        let wrong_profile = Value::Array(vec![
            Value::Text("id-willow/v2".to_owned()),
            Value::Text("area".to_owned()),
            Value::Text("home".to_owned()),
            Value::Array(vec![]),
            Value::Null,
            Value::Null,
        ]);
        let bytes = encode_canonical(&wrong_profile).unwrap();
        assert!(Area::from_canonical_bytes(&bytes).is_err());
    }

    fn area_strategy() -> impl Strategy<Value = Area> {
        (
            any::<String>(),
            prop::collection::vec(any::<String>(), 0..8),
            proptest::option::of(any::<i64>()),
            proptest::option::of(any::<i64>()),
        )
            .prop_map(|(namespace, path_prefix, start, end)| Area {
                namespace,
                path_prefix,
                time: TimeRange { start, end },
            })
    }

    /// Oracle: value equality under the canonical-CBOR Area codec.
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        #[test]
        fn generated_area_values_round_trip(area in area_strategy()) {
            let encoded = area.to_canonical_bytes().unwrap();
            prop_assert_eq!(Area::from_canonical_bytes(&encoded), Ok(area));
        }
    }

    fn area(ns: &str, path: &[&str], start: Option<i64>, end: Option<i64>) -> Area {
        Area {
            namespace: ns.to_owned(),
            path_prefix: path.iter().map(ToString::to_string).collect(),
            time: TimeRange { start, end },
        }
    }

    fn point(ns: &str, path: &[&str], time: i64) -> AreaPoint {
        AreaPoint {
            namespace: ns.to_owned(),
            path: path.iter().map(ToString::to_string).collect(),
            time,
        }
    }

    /// Oracle: the Meadowcap area model — containment and intersection
    /// are component-wise over namespace, path prefix and time range.
    #[test]
    fn includes_checks_all_three_axes() {
        let a = area("home", &["docs"], Some(100), Some(200));
        assert!(a.includes(&point("home", &["docs", "a.txt"], 150)));
        assert!(!a.includes(&point("work", &["docs", "a.txt"], 150)));
        assert!(!a.includes(&point("home", &["pics"], 150)));
        assert!(!a.includes(&point("home", &["docs"], 200))); // end exclusive
        assert!(a.includes(&point("home", &["docs"], 100))); // start inclusive
    }

    #[test]
    fn attenuation_may_only_narrow() {
        let parent = area("home", &["docs"], Some(0), Some(1000));
        let child = area("home", &["docs", "shared"], Some(100), Some(500));
        assert!(parent.contains(&child));
        assert!(!child.contains(&parent));
        let widened_time = area("home", &["docs", "shared"], Some(100), Some(2000));
        assert!(!parent.contains(&widened_time));
    }

    #[test]
    fn intersection_takes_the_narrower_axis_by_axis() {
        let a = area("home", &["docs"], Some(0), Some(300));
        let b = area("home", &["docs", "shared"], Some(100), Some(500));
        let both = a.intersect(&b);
        assert_eq!(
            both,
            Some(area("home", &["docs", "shared"], Some(100), Some(300)))
        );
        // Intersection is symmetric.
        assert_eq!(b.intersect(&a), both);
    }

    #[test]
    fn disjoint_areas_have_no_intersection() {
        let a = area("home", &["docs"], Some(0), Some(100));
        assert_eq!(
            a.intersect(&area("work", &["docs"], Some(0), Some(100))),
            None
        );
        assert_eq!(
            a.intersect(&area("home", &["pics"], Some(0), Some(100))),
            None
        );
        // Touching ranges share no instant (end-exclusive).
        assert_eq!(
            a.intersect(&area("home", &["docs"], Some(100), Some(200))),
            None
        );
    }

    #[test]
    fn whole_namespace_contains_every_point_in_it() {
        let a = Area::whole_namespace("home");
        assert!(a.includes(&point("home", &["any", "depth"], -5)));
        assert!(!a.includes(&point("other", &[], 0)));
    }
}
