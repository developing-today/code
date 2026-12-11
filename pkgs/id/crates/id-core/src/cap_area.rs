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
//! algebra is the one IdCapChain v2 attenuation needs: a delegated
//! capability's area must be contained in its parent's, and the area a
//! chain actually grants is the intersection of every link's area — an
//! empty intersection grants nothing. Wiring areas into
//! `graph::delegation` scopes and the `id-willow/v1` profile is later
//! work on #21527; the oracle for the semantics here is the Meadowcap
//! area model (namespace × path × time, component-wise).
//!
//! Time bounds are seconds since the Unix epoch. A range is
//! start-inclusive and end-exclusive; either bound may be open.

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
        if let (Some(s), Some(e)) = (start, end) {
            if s >= e {
                return None;
            }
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

    /// Whether `point` lies inside the area on all three axes.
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

#[cfg(test)]
mod tests {
    use super::{Area, AreaPoint, TimeRange};

    /// Oracle: the ID canonical-CBOR profile plus the Area value itself.
    #[test]
    fn canonical_bytes_round_trip_area_without_changing_its_meaning() {
        let expected = area("home", &["docs", "notes"], Some(-5), Some(200));
        let encoded = expected.to_canonical_bytes().unwrap();
        let decoded = Area::from_canonical_bytes(&encoded).unwrap();
        assert_eq!(decoded, expected);
        assert_eq!(decoded.to_canonical_bytes().unwrap(), encoded);
    }

    fn area(ns: &str, path: &[&str], start: Option<i64>, end: Option<i64>) -> Area {
        Area {
            namespace: ns.to_string(),
            path_prefix: path.iter().map(ToString::to_string).collect(),
            time: TimeRange { start, end },
        }
    }

    fn point(ns: &str, path: &[&str], time: i64) -> AreaPoint {
        AreaPoint {
            namespace: ns.to_string(),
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
