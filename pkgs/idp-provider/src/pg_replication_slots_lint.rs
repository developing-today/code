//! PostgreSQL `pg_replication_slots` wal_status alerting and
//! `max_slot_wal_keep_size` validation lint (issue #25388).
//!
//! Oracles: a slot whose `wal_status` leaves `reserved` is in
//! trouble by degrees — `extended` means retained WAL has passed
//! `wal_keep_size`, `unreserved` means it has passed
//! `max_slot_wal_keep_size` and the slot may lose WAL at the next
//! checkpoint, and `lost` means required WAL is already gone and
//! the slot is unusable. A replica with
//! `max_slot_wal_keep_size = -1` (unlimited) places no bound on
//! WAL growth at all, so retained WAL past the alert threshold
//! must page. An inactive slot still pins every byte it retains.

/// The alerting rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlotRule {
    /// `wal_status = extended`: retained WAL exceeds
    /// `wal_keep_size`; the slot is consuming the reserve.
    WalStatusExtended,
    /// `wal_status = unreserved`: retained WAL exceeds
    /// `max_slot_wal_keep_size`; WAL may be recycled at the
    /// next checkpoint and the replica can fall off.
    WalStatusUnreserved,
    /// `wal_status = lost`: required WAL has been removed;
    /// the slot can never be resumed.
    WalStatusLost,
    /// Retained WAL exceeds a finite
    /// `max_slot_wal_keep_size` by more than the configured
    /// threshold allows — the keep-size bound is not holding.
    RetainedExceedsKeepSize,
    /// `max_slot_wal_keep_size` is unlimited (-1) while the
    /// slot retains more WAL than the alert threshold:
    /// unbounded growth is possible.
    UnlimitedKeepSize,
    /// The slot is inactive yet retains WAL, pinning disk
    /// for a consumer that is not reading.
    InactiveSlotRetainingWal,
}

/// `pg_replication_slots.wal_status`, decoded.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WalStatus {
    Reserved,
    Extended,
    Unreserved,
    Lost,
}

impl WalStatus {
    /// Decode the textual status; unknown values are rejected
    /// rather than silently treated as healthy.
    pub fn parse(text: &str) -> Option<WalStatus> {
        match text.trim() {
            "reserved" => Some(WalStatus::Reserved),
            "extended" => Some(WalStatus::Extended),
            "unreserved" => Some(WalStatus::Unreserved),
            "lost" => Some(WalStatus::Lost),
            _ => None,
        }
    }
}

/// One row of `pg_replication_slots` (the columns this lint
/// reasons about).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SlotObservation {
    pub slot_name: String,
    pub active: bool,
    pub wal_status: WalStatus,
    /// WAL bytes the slot currently retains (for example from
    /// `pg_wal_lsn_diff(pg_current_wal_lsn(), restart_lsn)`).
    pub retained_wal_bytes: u64,
}

/// The operator's thresholds for one server.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SlotPolicy {
    /// `max_slot_wal_keep_size` in bytes; `None` models the
    /// `-1` (unlimited) setting.
    pub max_slot_wal_keep_size_bytes: Option<u64>,
    /// Retained-WAL level at which an unlimited keep size
    /// starts to page.
    pub alert_threshold_bytes: u64,
}

/// One alerting finding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SlotFinding {
    pub rule: SlotRule,
    pub slot_name: String,
    pub detail: String,
}

fn finding(rule: SlotRule, slot: &SlotObservation, detail: String) -> SlotFinding {
    SlotFinding {
        rule,
        slot_name: slot.slot_name.clone(),
        detail,
    }
}

/// Audit slot observations against the policy. Every rule is
/// evaluated independently; a single slot may raise several
/// findings, ordered status first, then size, then activity.
pub fn audit_slots(slots: &[SlotObservation], policy: &SlotPolicy) -> Vec<SlotFinding> {
    let mut out = Vec::new();
    for slot in slots {
        match slot.wal_status {
            WalStatus::Extended => out.push(finding(
                SlotRule::WalStatusExtended,
                slot,
                "wal_status=extended: retained WAL exceeds wal_keep_size".to_string(),
            )),
            WalStatus::Unreserved => out.push(finding(
                SlotRule::WalStatusUnreserved,
                slot,
                "wal_status=unreserved: retained WAL exceeds max_slot_wal_keep_size; \
                 WAL may be recycled at the next checkpoint"
                    .to_string(),
            )),
            WalStatus::Lost => out.push(finding(
                SlotRule::WalStatusLost,
                slot,
                "wal_status=lost: required WAL already removed; slot is unusable"
                    .to_string(),
            )),
            WalStatus::Reserved => {}
        }
        match policy.max_slot_wal_keep_size_bytes {
            Some(limit) => {
                if slot.retained_wal_bytes > limit {
                    out.push(finding(
                        SlotRule::RetainedExceedsKeepSize,
                        slot,
                        format!(
                            "retained WAL {} bytes exceeds max_slot_wal_keep_size {} bytes",
                            slot.retained_wal_bytes, limit
                        ),
                    ));
                }
            }
            None => {
                if slot.retained_wal_bytes > policy.alert_threshold_bytes {
                    out.push(finding(
                        SlotRule::UnlimitedKeepSize,
                        slot,
                        format!(
                            "max_slot_wal_keep_size is unlimited (-1) and the slot retains \
                             {} bytes, past the {}-byte alert threshold",
                            slot.retained_wal_bytes, policy.alert_threshold_bytes
                        ),
                    ));
                }
            }
        }
        if !slot.active && slot.retained_wal_bytes > 0 {
            out.push(finding(
                SlotRule::InactiveSlotRetainingWal,
                slot,
                format!(
                    "inactive slot retains {} bytes of WAL",
                    slot.retained_wal_bytes
                ),
            ));
        }
    }
    out
}

/// Parse a PostgreSQL size literal (`1024`, `512kB`, `16MB`,
/// `1GB`, `-1`) into bytes. `-1` decodes to `Ok(None)` — the
/// unlimited keep size. Units are powers of 1024, as in
/// PostgreSQL. Malformed input is an error, never a guess.
pub fn parse_pg_size_bytes(text: &str) -> Result<Option<u64>, String> {
    let t = text.trim();
    if t == "-1" {
        return Ok(None);
    }
    let split = t.find(|c: char| c.is_ascii_alphabetic());
    let (num, unit) = match split {
        Some(i) => (&t[..i], &t[i..]),
        None => (t, ""),
    };
    let value: u64 = num
        .trim()
        .parse()
        .map_err(|_| format!("invalid size literal: {text:?}"))?;
    let multiplier: u64 = match unit.trim() {
        "" | "B" => 1,
        "kB" => 1024,
        "MB" => 1024 * 1024,
        "GB" => 1024 * 1024 * 1024,
        "TB" => 1024 * 1024 * 1024 * 1024,
        other => return Err(format!("unknown size unit: {other:?}")),
    };
    value
        .checked_mul(multiplier)
        .map(Some)
        .ok_or_else(|| format!("size literal overflows u64: {text:?}"))
}

/// Parse a pipe-separated `pg_replication_slots` dump, one
/// slot per line: `slot_name | active | wal_status |
/// retained_wal_bytes`. Blank lines and `#` comments are
/// skipped; any malformed row is an error naming its line.
pub fn parse_slots_dump(text: &str) -> Result<Vec<SlotObservation>, String> {
    let mut out = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('|').map(|f| f.trim()).collect();
        if fields.len() != 4 {
            return Err(format!(
                "line {}: expected 4 pipe-separated fields, got {}",
                idx + 1,
                fields.len()
            ));
        }
        let active = match fields[1] {
            "t" | "true" => true,
            "f" | "false" => false,
            other => return Err(format!("line {}: bad active flag {other:?}", idx + 1)),
        };
        let wal_status = WalStatus::parse(fields[2])
            .ok_or_else(|| format!("line {}: unknown wal_status {:?}", idx + 1, fields[2]))?;
        let retained_wal_bytes: u64 = fields[3]
            .parse()
            .map_err(|_| format!("line {}: bad retained_wal_bytes {:?}", idx + 1, fields[3]))?;
        out.push(SlotObservation {
            slot_name: fields[0].to_string(),
            active,
            wal_status,
            retained_wal_bytes,
        });
    }
    Ok(out)
}
