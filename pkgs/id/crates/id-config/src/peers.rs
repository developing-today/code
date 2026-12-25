//! The peer plane of the config document: `peers[]`.
//!
//! First part of slice 9111-03 in the #9111 record: §3.2 (peer entries),
//! the `peers[]` rule of §6.3 (one entry per peer, a duplicate `peer_id`
//! is a load error), §6.4 (unknown keys in `peers[]` fail closed) and the
//! peer-class consistency checks of §6.5 step 3. The entry is the #9141
//! `PeerPolicy` (record §2 to §4) with the fan-out fields `timeout_ms`
//! and `priority` added.
//!
//! The class is a ceiling and `operations` is the actual grant (#9141
//! §3). Load-time validation rejects a grant the class can never use, so
//! an operator sees the mistake instead of a silent runtime denial:
//!
//! - `relay_granted` only with `fully_trusted` (record §3.2, §7.3);
//! - the `relay` operation only with `fully_trusted` and `relay_granted`;
//! - `send_only` has no `sync.accept` (inbound is class-forbidden);
//! - `accept_signed_from` has no `sync.send` (it grants no outbound sends);
//! - `unknown` has no operations.
//!
//! `peers[].overrides` is the per-operation layer of record §3.3 and
//! §6.2: a map from an operation name to the link adapter and timeout to
//! use for that operation with this peer. An override may choose only
//! those two things (record §3.3, Q9); class, gates, signature, replay and
//! tenant checks are not keys, so naming one is an unknown key and rejects
//! the document (§6.4). Load also rejects an override for an operation the
//! entry does not grant (it could never apply), an adapter this build does
//! not advertise (§6.5 step 4), and a timeout outside
//! `1 ..= PER_PEER_TIMEOUT_MS_LIMIT`. The `relay` operation's timing
//! belongs to the fan-out plane, so it takes no override.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{ADVERTISED_LINK_ADAPTERS, ConfigError, PER_PEER_TIMEOUT_MS_LIMIT};

/// A peer's trust class (#9141 §2). A directional policy label, never a
/// cryptographic fact. Defaults to [`PeerClass::Unknown`].
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum PeerClass {
    /// Broad configured operations in both directions; never a
    /// validation bypass.
    FullyTrusted,
    /// We send to this peer and never accept peer-originated data.
    SendOnly,
    /// Inbound acceptance only, for objects passing the full gate.
    AcceptSignedFrom,
    /// No configured trust: deny everything.
    #[default]
    Unknown,
}

impl PeerClass {
    /// The wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FullyTrusted => "fully_trusted",
            Self::SendOnly => "send_only",
            Self::AcceptSignedFrom => "accept_signed_from",
            Self::Unknown => "unknown",
        }
    }

    /// Returns `true` when this peer has no configured trust (`PeerClass::Unknown`).
    #[must_use]
    pub const fn is_unknown(self) -> bool {
        matches!(self, Self::Unknown)
    }

    /// Returns `true` when this peer class may accept inbound peer-originated data.
    #[must_use]
    pub const fn allows_inbound(self) -> bool {
        matches!(self, Self::FullyTrusted | Self::AcceptSignedFrom)
    }

    /// Returns `true` when this peer class may send outbound data.
    #[must_use]
    pub const fn allows_outbound(self) -> bool {
        matches!(self, Self::FullyTrusted | Self::SendOnly)
    }
}

/// An operation a peer entry may grant (record §3.2, the #9141 matrix
/// operations).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PeerOperation {
    /// Accept peer-originated data (inbound).
    #[serde(rename = "sync.accept")]
    SyncAccept,
    /// Send already-accepted data to the peer (outbound read).
    #[serde(rename = "sync.send")]
    SyncSend,
    /// Ask this peer a query.
    #[serde(rename = "query.out")]
    QueryOut,
    /// Answer this peer's queries.
    #[serde(rename = "query.answer")]
    QueryAnswer,
    /// Relay a third party's query; governed only by `relay_granted`.
    #[serde(rename = "relay")]
    Relay,
}

impl PeerOperation {
    /// The wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SyncAccept => "sync.accept",
            Self::SyncSend => "sync.send",
            Self::QueryOut => "query.out",
            Self::QueryAnswer => "query.answer",
            Self::Relay => "relay",
        }
    }

    /// Returns `true` when this operation is [`PeerOperation::Relay`].
    #[must_use]
    pub const fn is_relay(self) -> bool {
        matches!(self, Self::Relay)
    }
}

/// A per-operation override on one peer (record §3.3). Only the adapter
/// and the timeout can be chosen; an absent key or `null` keeps the
/// link-kind default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationOverride {
    /// The link adapter for this operation with this peer. Must be one
    /// this build advertises.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter: Option<String>,
    /// The timeout in milliseconds for this operation with this peer,
    /// within `1 ..= PER_PEER_TIMEOUT_MS_LIMIT`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

impl OperationOverride {
    /// Returns `true` when neither an adapter nor a timeout override is set.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.adapter.is_none() && self.timeout_ms.is_none()
    }
}

/// One peer relationship (record §3.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerEntry {
    /// The peer's signing identity. Required, non-empty, unique in the
    /// document.
    pub peer_id: String,
    /// Trust class. Default `unknown`.
    #[serde(default)]
    pub class: PeerClass,
    /// Operations granted, each at most once. Default none. The resolved
    /// form is sorted, so authoring order carries no meaning.
    #[serde(default)]
    pub operations: Vec<PeerOperation>,
    /// Separate relay grant. Default false; only with `fully_trusted`.
    #[serde(default)]
    pub relay_granted: bool,
    /// Scope the policy applies to. Absent means the deployment's default
    /// scope; present must be non-empty.
    #[serde(default)]
    pub scope: Option<String>,
    /// Monotonic per-peer policy version (#9141 §2). Required.
    pub policy_version: u64,
    /// RFC 3339 instant the policy comes into force, if bounded.
    /// Fractional seconds are preserved exactly, with no precision limit.
    #[serde(default)]
    pub valid_from: Option<String>,
    /// RFC 3339 instant the policy stops being in force, if bounded. Must
    /// be after `valid_from` when both are set. Fractional seconds are
    /// preserved exactly, with no precision limit.
    #[serde(default)]
    pub expires_at: Option<String>,
    /// Per-peer timeout in milliseconds (record §7.2), within
    /// `1 ..= PER_PEER_TIMEOUT_MS_LIMIT`. Default none: the fan-out
    /// `per_peer_timeout_ms` applies.
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    /// Fan-out ask order (record §7.1). Default none: list position.
    #[serde(default)]
    pub priority: Option<u32>,
    /// Per-operation overrides keyed by operation name (record §3.3).
    /// Default none. Omitted from the canonical encoding when empty, so an
    /// entry without overrides keeps its digest.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<PeerOperation, OperationOverride>,
}

impl PeerEntry {
    /// Returns `true` when `operation` is granted by this peer entry.
    #[must_use]
    pub fn grants(&self, operation: PeerOperation) -> bool {
        self.operations.contains(&operation)
    }

    /// Returns `true` when either `valid_from` or `expires_at` bounds this peer policy.
    #[must_use]
    pub const fn has_validity_window(&self) -> bool {
        self.valid_from.is_some() || self.expires_at.is_some()
    }

    /// Number of per-operation overrides configured on this peer entry.
    #[must_use]
    pub fn override_count(&self) -> usize {
        self.overrides.len()
    }

    /// Effective timeout in milliseconds for `operation`, falling back from the
    /// per-operation override to the per-peer timeout to `fanout_default_ms`.
    #[must_use]
    pub fn effective_timeout_ms(&self, operation: PeerOperation, fanout_default_ms: u64) -> u64 {
        self.overrides
            .get(&operation)
            .and_then(|over| over.timeout_ms)
            .or(self.timeout_ms)
            .unwrap_or(fanout_default_ms)
    }

    /// Check this entry on its own: identity, scope, class consistency,
    /// validity window and timeout.
    fn validate(&self) -> Result<(), ConfigError> {
        let peer = || self.peer_id.clone();
        if self.peer_id.trim().is_empty() {
            return Err(ConfigError::EmptyPeerId);
        }
        if self
            .scope
            .as_deref()
            .is_some_and(|scope| scope.trim().is_empty())
        {
            return Err(ConfigError::EmptyPeerScope(peer()));
        }
        let mut seen = BTreeSet::new();
        for &operation in &self.operations {
            if !seen.insert(operation) {
                return Err(ConfigError::DuplicatePeerOperation {
                    peer_id: peer(),
                    operation: operation.as_str(),
                });
            }
        }
        if let Some(rule) = self.class_conflict() {
            return Err(ConfigError::PeerClassConflict {
                peer_id: peer(),
                class: self.class.as_str(),
                rule,
            });
        }
        let from = self.instant("valid_from", self.valid_from.as_deref())?;
        let until = self.instant("expires_at", self.expires_at.as_deref())?;
        if let (Some(from), Some(until)) = (from, until)
            && until <= from
        {
            return Err(ConfigError::EmptyPeerWindow(peer()));
        }
        if let Some(timeout) = self.timeout_ms
            && (timeout == 0 || timeout > PER_PEER_TIMEOUT_MS_LIMIT)
        {
            return Err(ConfigError::OutOfRange {
                field: "peers[].timeout_ms",
                value: timeout,
                limit: PER_PEER_TIMEOUT_MS_LIMIT,
            });
        }
        self.validate_overrides()
    }

    /// Check each per-operation override.
    fn validate_overrides(&self) -> Result<(), ConfigError> {
        for (&operation, over) in &self.overrides {
            let rule = if operation == PeerOperation::Relay {
                Some("relay takes no override; its timing is in fanout")
            } else if !self.operations.contains(&operation) {
                Some("the entry does not grant this operation")
            } else {
                None
            };
            if let Some(rule) = rule {
                return Err(ConfigError::InvalidOperationOverride {
                    peer_id: self.peer_id.clone(),
                    operation: operation.as_str(),
                    rule,
                });
            }
            if let Some(adapter) = &over.adapter
                && !ADVERTISED_LINK_ADAPTERS.contains(&adapter.as_str())
            {
                return Err(ConfigError::UnadvertisedOverrideAdapter {
                    peer_id: self.peer_id.clone(),
                    operation: operation.as_str(),
                    adapter: adapter.clone(),
                });
            }
            if let Some(timeout) = over.timeout_ms
                && (timeout == 0 || timeout > PER_PEER_TIMEOUT_MS_LIMIT)
            {
                return Err(ConfigError::OutOfRange {
                    field: "peers[].overrides.timeout_ms",
                    value: timeout,
                    limit: PER_PEER_TIMEOUT_MS_LIMIT,
                });
            }
        }
        Ok(())
    }

    /// The first class-consistency rule this entry breaks, if any.
    fn class_conflict(&self) -> Option<&'static str> {
        let grants = |operation| self.operations.contains(&operation);
        if self.relay_granted && self.class != PeerClass::FullyTrusted {
            return Some("relay_granted is only allowed with class fully_trusted");
        }
        if grants(PeerOperation::Relay) && !self.relay_granted {
            return Some("the relay operation needs relay_granted");
        }
        match self.class {
            PeerClass::Unknown if !self.operations.is_empty() => {
                Some("class unknown grants no operations")
            }
            PeerClass::SendOnly if grants(PeerOperation::SyncAccept) => {
                Some("class send_only never accepts inbound data (sync.accept)")
            }
            PeerClass::AcceptSignedFrom if grants(PeerOperation::SyncSend) => {
                Some("class accept_signed_from grants no outbound sends (sync.send)")
            }
            _ => None,
        }
    }

    fn instant(
        &self,
        field: &'static str,
        text: Option<&str>,
    ) -> Result<Option<PeerInstant>, ConfigError> {
        text.map(|text| {
            parse_rfc3339(text).ok_or_else(|| ConfigError::InvalidPeerInstant {
                peer_id: self.peer_id.clone(),
                field,
                value: text.to_owned(),
            })
        })
        .transpose()
    }

    /// The resolved form: operations in canonical order, and overrides
    /// that set nothing dropped.
    fn resolved(&self) -> Self {
        let mut entry = self.clone();
        entry.operations.sort();
        entry
            .overrides
            .retain(|_, over| over.adapter.is_some() || over.timeout_ms.is_some());
        entry
    }
}

/// Validate every peer entry and the one-entry-per-peer rule.
pub(crate) fn validate(peers: &[PeerEntry]) -> Result<(), ConfigError> {
    let mut ids = BTreeSet::new();
    for entry in peers {
        entry.validate()?;
        if !ids.insert(entry.peer_id.as_str()) {
            return Err(ConfigError::DuplicatePeer(entry.peer_id.clone()));
        }
    }
    Ok(())
}

/// The resolved peer plane: sorted by `peer_id`, each entry's operations
/// sorted, so authoring order never changes the digest.
pub(crate) fn resolved(peers: &[PeerEntry]) -> Vec<PeerEntry> {
    let mut out: Vec<PeerEntry> = peers.iter().map(PeerEntry::resolved).collect();
    out.sort_by(|a, b| a.peer_id.cmp(&b.peer_id));
    out
}

/// Exact decimal instant. The fraction contains only digits, with trailing
/// zeroes removed, so lexicographic ordering agrees with numeric ordering.
/// Seconds are floor seconds, including for instants before the Unix epoch.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct PeerInstant {
    seconds: i128,
    fraction: String,
}

impl PeerInstant {
    pub(crate) fn from_unix_nanos(nanos: i128) -> Self {
        Self {
            seconds: nanos.div_euclid(1_000_000_000),
            fraction: format!("{:09}", nanos.rem_euclid(1_000_000_000))
                .trim_end_matches('0')
                .to_owned(),
        }
    }
}

/// An exact RFC 3339 date-time
/// (`YYYY-MM-DDTHH:MM:SS[.fraction](Z|+HH:MM|-HH:MM)`), or `None` if the
/// text is not one. Arbitrarily long fractions are compared as decimal
/// digits: they are never truncated or rounded to floating point.
pub(crate) fn parse_rfc3339(text: &str) -> Option<PeerInstant> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 || !text.is_ascii() {
        return None;
    }
    let number = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = &text[range];
        if part.bytes().all(|b| b.is_ascii_digit()) {
            part.parse().ok()
        } else {
            None
        }
    };
    let separators = [(4, b'-'), (7, b'-'), (13, b':'), (16, b':')];
    if separators.iter().any(|&(at, sep)| bytes[at] != sep) || !matches!(bytes[10], b'T' | b't') {
        return None;
    }
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut rest = &text[19..];
    let mut fraction_digits = String::new();
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        fraction_digits = fraction[..digits].trim_end_matches('0').to_owned();
        rest = &fraction[digits..];
    }
    let offset = match rest {
        "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            if rest.len() != 6 || rest.as_bytes()[3] != b':' {
                return None;
            }
            let hours: i64 = rest[1..3].parse().ok()?;
            let minutes: i64 = rest[4..6].parse().ok()?;
            if !rest[1..3]
                .bytes()
                .chain(rest[4..6].bytes())
                .all(|b| b.is_ascii_digit())
                || hours > 23
                || minutes > 59
            {
                return None;
            }
            sign * (hours * 3600 + minutes * 60)
        }
    };
    let days = days_from_civil(year, month, day);
    Some(PeerInstant {
        seconds: i128::from(days * 86_400 + hour * 3600 + minute * 60 + second - offset),
        fraction: fraction_digits,
    })
}

const fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

const fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap_year(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date (H. Hinnant's
/// `days_from_civil`).
const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = (month + 9) % 12;
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::{PeerInstant, parse_rfc3339};

    fn nanos(value: i128) -> Option<PeerInstant> {
        Some(PeerInstant::from_unix_nanos(value))
    }

    #[test]
    fn rfc3339_instants() {
        // Oracle: known Unix epoch values, including the exact fractional part.
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), nanos(0));
        assert_eq!(
            parse_rfc3339("2000-03-01T00:00:00Z"),
            nanos(951_868_800_000_000_000)
        );
        assert_eq!(
            parse_rfc3339("2026-11-25T06:00:00.123Z"),
            nanos(1_795_586_400_123_000_000)
        );
        assert_eq!(
            parse_rfc3339("2026-11-25T07:30:00+01:30"),
            parse_rfc3339("2026-11-25T06:00:00Z")
        );
        assert_eq!(
            parse_rfc3339("2024-02-29T00:00:00Z"),
            nanos(1_709_164_800_000_000_000)
        );
        assert_eq!(parse_rfc3339("1969-12-31T23:59:59.9Z"), nanos(-100_000_000));
        for bad in [
            "",
            "2026-11-25",
            "2026-11-25 06:00:00Z",
            "2026-13-01T00:00:00Z",
            "2023-02-29T00:00:00Z",
            "2026-11-25T24:00:00Z",
            "2026-11-25T06:00:00",
            "2026-11-25T06:00:00.Z",
            "2026-11-25T06:00:00+0100",
            "2026-11-25T06:00:00+01:60",
            "+026-11-25T06:00:00Z",
        ] {
            assert_eq!(parse_rfc3339(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn peer_policy_observability_helpers() {
        use super::{OperationOverride, PeerClass, PeerEntry, PeerOperation};
        use std::collections::BTreeMap;

        assert!(PeerClass::Unknown.is_unknown());
        assert!(!PeerClass::Unknown.allows_inbound());
        assert!(!PeerClass::Unknown.allows_outbound());
        assert!(PeerClass::FullyTrusted.allows_inbound());
        assert!(PeerClass::FullyTrusted.allows_outbound());
        assert!(!PeerClass::SendOnly.allows_inbound());
        assert!(PeerClass::SendOnly.allows_outbound());
        assert!(PeerClass::AcceptSignedFrom.allows_inbound());
        assert!(!PeerClass::AcceptSignedFrom.allows_outbound());

        assert!(PeerOperation::Relay.is_relay());
        assert!(!PeerOperation::SyncSend.is_relay());

        assert!(OperationOverride::default().is_empty());
        let custom_override = OperationOverride {
            adapter: None,
            timeout_ms: Some(1500),
        };
        assert!(!custom_override.is_empty());

        let mut overrides = BTreeMap::new();
        overrides.insert(PeerOperation::QueryOut, custom_override);
        let entry = PeerEntry {
            peer_id: "peer-1".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: vec![PeerOperation::SyncSend, PeerOperation::QueryOut],
            relay_granted: false,
            scope: None,
            policy_version: 1,
            valid_from: Some("2026-01-01T00:00:00Z".to_owned()),
            expires_at: None,
            timeout_ms: Some(3000),
            priority: Some(1),
            overrides,
        };
        assert!(entry.grants(PeerOperation::SyncSend));
        assert!(!entry.grants(PeerOperation::Relay));
        assert!(entry.has_validity_window());
        assert_eq!(entry.override_count(), 1);
        assert_eq!(
            entry.effective_timeout_ms(PeerOperation::QueryOut, 5000),
            1500
        );
        assert_eq!(
            entry.effective_timeout_ms(PeerOperation::SyncSend, 5000),
            3000
        );
    }
}
