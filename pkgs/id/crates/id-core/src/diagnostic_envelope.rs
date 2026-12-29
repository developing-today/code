//! The diagnostic envelope: what may leave a host as general telemetry
//! (IDEA-0067, #22119).
//!
//! A [`DiagnosticEnvelope`] holds only the allowlisted fields: operation
//! category, capability class, app version, outcome, evidence source and
//! an hour-wide time bucket, plus counters kept apart (attempts, admitted
//! operations, fuel, bytes sent and bytes decoded). Its type has no field
//! for a resource name, a payload, a bearer grant or a relationship hash,
//! so none can be exported by mistake.
//!
//! [`DiagnosticEnvelope::from_record`] builds an envelope from a loose
//! key-value record. Fields off the allowlist are dropped and named in
//! [`Built::dropped`] (names only, never values). A token-like value in
//! an allowlisted field refuses the record instead of being redacted.
//!
//! [`aggregate`] counts envelopes by category and outcome and suppresses
//! cells under a floor, so a rare event cannot single out one user.
//!
//! The vocabulary matches the local policy helper
//! `scripts/diagnostic_envelope.py`. Export transport, consent and
//! retention are host wiring and stay on #22119.

use std::collections::BTreeMap;
use std::fmt;

/// The fields an envelope may carry, in export order.
pub const ALLOWLIST: [&str; 5] = [
    "operation_category",
    "capability_class",
    "app_version",
    "outcome",
    "evidence_source",
];

/// Cells with fewer envelopes than this are left out of an aggregate.
pub const SMALL_CELL_FLOOR: u64 = 5;

/// Seconds in one time bucket.
pub const BUCKET_SECS: u64 = 3_600;

macro_rules! vocabulary {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $(
                #[doc = $text]
                $variant,
            )+
        }

        impl $name {
            /// The exported word.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)+
                }
            }

            /// The value for an exported word.
            #[must_use]
            pub fn parse(text: &str) -> Option<Self> {
                match text {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

vocabulary!(
    /// What kind of operation the envelope describes.
    Category {
        Sync => "sync",
        Share => "share",
        Auth => "auth",
        Storage => "storage",
        Render => "render",
        Network => "network",
        Update => "update",
        Other => "other",
    }
);

vocabulary!(
    /// How the operation ended.
    Outcome {
        Ok => "ok",
        Refused => "refused",
        Error => "error",
        Timeout => "timeout",
        Cancelled => "cancelled",
    }
);

vocabulary!(
    /// Who observed the outcome.
    EvidenceSource {
        Local => "local",
        Peer => "peer",
        Server => "server",
        SelfTest => "self-test",
    }
);

/// Counters kept apart, never summed into one number.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiagnosticCounts {
    /// Operations attempted.
    pub attempts: u64,
    /// Operations admitted.
    pub admitted: u64,
    /// Fuel spent.
    pub fuel: u64,
    /// Bytes sent.
    pub bytes_sent: u64,
    /// Bytes decoded.
    pub bytes_decoded: u64,
}

/// One exportable diagnostic record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticEnvelope {
    /// The operation category.
    pub category: Category,
    /// The capability class, a short lowercase word such as `store`.
    pub capability_class: String,
    /// The app version, `x.y.z`.
    pub app_version: (u32, u32, u32),
    /// The outcome.
    pub outcome: Outcome,
    /// Who observed it.
    pub evidence: EvidenceSource,
    /// The start of the hour it happened in, unix seconds, if known.
    pub time_bucket: Option<u64>,
    /// The counters.
    pub counts: DiagnosticCounts,
}

/// An envelope and the names of the fields left out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The envelope.
    pub envelope: DiagnosticEnvelope,
    /// Fields the record carried that are not on the allowlist, sorted.
    pub dropped: Vec<String>,
}

/// Why a record could not become an envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvelopeError {
    /// An allowlisted field is missing or empty.
    Missing(&'static str),
    /// A value is not in the field's vocabulary or shape.
    Invalid(&'static str),
    /// A value looks like a secret token.
    TokenLike(&'static str),
}

impl fmt::Display for EnvelopeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(field) => write!(f, "allowlisted field {field} is missing or empty"),
            Self::Invalid(field) => write!(f, "field {field} is outside its vocabulary"),
            Self::TokenLike(field) => write!(f, "field {field} looks like a secret token"),
        }
    }
}

impl std::error::Error for EnvelopeError {}

/// The start of the hour `unix_secs` falls in.
#[must_use]
pub const fn bucket(unix_secs: u64) -> u64 {
    unix_secs - unix_secs % BUCKET_SECS
}

fn token_like(value: &str) -> bool {
    value.len() >= 24
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn version(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.split('.');
    let mut next = || {
        parts
            .next()
            .filter(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|part| part.parse().ok())
    };
    let parsed = (next()?, next()?, next()?);
    parts.next().is_none().then_some(parsed)
}

fn capability_class(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 32
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
}

impl DiagnosticEnvelope {
    /// Build an envelope from a loose record. `timestamp`, if present, is
    /// unix seconds and is bucketed to the hour; it is not reported as
    /// dropped.
    ///
    /// # Errors
    ///
    /// [`EnvelopeError`] for a missing, invalid or token-like value.
    pub fn from_record(
        record: &BTreeMap<String, String>,
        counts: DiagnosticCounts,
    ) -> Result<Built, EnvelopeError> {
        let field = |name: &'static str| -> Result<&str, EnvelopeError> {
            let value = record
                .get(name)
                .map(String::as_str)
                .filter(|value| !value.is_empty())
                .ok_or(EnvelopeError::Missing(name))?;
            if token_like(value) {
                return Err(EnvelopeError::TokenLike(name));
            }
            Ok(value)
        };
        let category = Category::parse(field("operation_category")?)
            .ok_or(EnvelopeError::Invalid("operation_category"))?;
        let class = field("capability_class")?;
        if !capability_class(class) {
            return Err(EnvelopeError::Invalid("capability_class"));
        }
        let app_version =
            version(field("app_version")?).ok_or(EnvelopeError::Invalid("app_version"))?;
        let outcome = Outcome::parse(field("outcome")?).ok_or(EnvelopeError::Invalid("outcome"))?;
        let evidence = EvidenceSource::parse(field("evidence_source")?)
            .ok_or(EnvelopeError::Invalid("evidence_source"))?;
        let time_bucket = match record.get("timestamp") {
            None => None,
            Some(text) => Some(bucket(
                text.parse::<u64>()
                    .map_err(|_error| EnvelopeError::Invalid("timestamp"))?,
            )),
        };
        let dropped = record
            .keys()
            .filter(|key| key.as_str() != "timestamp" && !ALLOWLIST.contains(&key.as_str()))
            .cloned()
            .collect();
        Ok(Built {
            envelope: Self {
                category,
                capability_class: class.to_owned(),
                app_version,
                outcome,
                evidence,
                time_bucket,
                counts,
            },
            dropped,
        })
    }

    /// The export form: the allowlisted fields, the time bucket and the
    /// counters, and nothing else.
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        let (major, minor, patch) = self.app_version;
        let mut object = serde_json::Map::new();
        object.insert("operation_category".into(), self.category.as_str().into());
        object.insert(
            "capability_class".into(),
            self.capability_class.clone().into(),
        );
        object.insert(
            "app_version".into(),
            format!("{major}.{minor}.{patch}").into(),
        );
        object.insert("outcome".into(), self.outcome.as_str().into());
        object.insert("evidence_source".into(), self.evidence.as_str().into());
        if let Some(time_bucket) = self.time_bucket {
            object.insert("time_bucket".into(), time_bucket.into());
        }
        let counts = self.counts;
        object.insert(
            "counts".into(),
            serde_json::json!({
                "attempts": counts.attempts,
                "admitted": counts.admitted,
                "fuel": counts.fuel,
                "bytes_sent": counts.bytes_sent,
                "bytes_decoded": counts.bytes_decoded,
            }),
        );
        serde_json::Value::Object(object)
    }
}

/// Envelopes counted by category and outcome, leaving out cells with
/// fewer than `floor` envelopes.
#[must_use]
pub fn aggregate(
    envelopes: &[DiagnosticEnvelope],
    floor: u64,
) -> BTreeMap<(Category, Outcome), u64> {
    let mut counts = BTreeMap::new();
    for envelope in envelopes {
        *counts
            .entry((envelope.category, envelope.outcome))
            .or_insert(0) += 1;
    }
    counts.retain(|_, count| *count >= floor);
    counts
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn record(extra: &[(&str, &str)]) -> BTreeMap<String, String> {
        let mut record: BTreeMap<String, String> = [
            ("operation_category", "sync"),
            ("capability_class", "store"),
            ("app_version", "1.2.3"),
            ("outcome", "ok"),
            ("evidence_source", "local"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        for (k, v) in extra {
            record.insert((*k).to_owned(), (*v).to_owned());
        }
        record
    }

    #[test]
    fn unlisted_fields_are_dropped_by_name_and_never_exported() {
        let built = DiagnosticEnvelope::from_record(
            &record(&[
                ("timestamp", "3659"),
                ("resource_name", "secret-doc"),
                ("payload", "..."),
            ]),
            DiagnosticCounts {
                attempts: 3,
                admitted: 2,
                fuel: 900,
                bytes_sent: 10,
                bytes_decoded: 40,
            },
        )
        .unwrap();
        assert_eq!(
            built.dropped,
            vec!["payload".to_owned(), "resource_name".to_owned()]
        );
        assert_eq!(built.envelope.time_bucket, Some(3_600));
        let json = built.envelope.to_json();
        let text = json.to_string();
        assert!(!text.contains("secret-doc"));
        let keys: std::collections::BTreeSet<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            [
                "app_version",
                "capability_class",
                "counts",
                "evidence_source",
                "operation_category",
                "outcome",
                "time_bucket",
            ]
            .into_iter()
            .collect()
        );
        assert_eq!(json["counts"]["admitted"], 2);
        assert_eq!(json["app_version"], "1.2.3");
    }

    #[test]
    fn token_like_or_unknown_values_refuse_the_record() {
        let token = "abcdefghijklmnopqrstuvwxyz0123";
        assert_eq!(
            DiagnosticEnvelope::from_record(
                &record(&[("capability_class", token)]),
                DiagnosticCounts::default()
            )
            .unwrap_err(),
            EnvelopeError::TokenLike("capability_class")
        );
        for (field, value) in [
            ("operation_category", "mining"),
            ("outcome", "maybe"),
            ("evidence_source", "rumour"),
            ("app_version", "1.2"),
            ("app_version", "1.2.3.4"),
            ("capability_class", "Store Room"),
            ("timestamp", "yesterday"),
        ] {
            assert!(
                matches!(
                    DiagnosticEnvelope::from_record(
                        &record(&[(field, value)]),
                        DiagnosticCounts::default()
                    ),
                    Err(EnvelopeError::Invalid(_))
                ),
                "{field}={value}"
            );
        }
        let mut missing = record(&[]);
        missing.remove("outcome");
        assert_eq!(
            DiagnosticEnvelope::from_record(&missing, DiagnosticCounts::default()).unwrap_err(),
            EnvelopeError::Missing("outcome")
        );
    }

    #[test]
    fn aggregates_suppress_small_cells() {
        let envelope = |outcome: &str| {
            DiagnosticEnvelope::from_record(
                &record(&[("outcome", outcome)]),
                DiagnosticCounts::default(),
            )
            .unwrap()
            .envelope
        };
        let mut envelopes: Vec<DiagnosticEnvelope> = (0..6).map(|_| envelope("ok")).collect();
        envelopes.push(envelope("refused"));
        let counts = aggregate(&envelopes, SMALL_CELL_FLOOR);
        assert_eq!(counts.get(&(Category::Sync, Outcome::Ok)), Some(&6));
        assert_eq!(counts.get(&(Category::Sync, Outcome::Refused)), None);
    }

    #[test]
    fn vocabulary_words_round_trip() {
        for word in [
            "sync", "share", "auth", "storage", "render", "network", "update", "other",
        ] {
            assert_eq!(Category::parse(word).unwrap().as_str(), word);
        }
        assert_eq!(
            EvidenceSource::parse("self-test"),
            Some(EvidenceSource::SelfTest)
        );
        assert_eq!(bucket(7_199), 3_600);
    }
}
