//! The directory's relay duty for guardian recovery (#2382).
//!
//! The server role is relay and timestamp only. A [`RecoveryRelay`]
//! keeps every recovery annex record and every keyset record it is
//! handed, and attests the time it first saw each one. It decides
//! nothing: [`crate::recovery::RecoveryEvidence`] weighs what it
//! relays, so the relay's only power is time.
//!
//! That power is bounded in the safe direction. Every record must
//! verify before it is kept, so the relay cannot forge an approval or a
//! request. A first-seen time is written once and never moves, so
//! sending a record again cannot shorten a delay. A request is never
//! attested before its own `created_at`, matching the verifier's
//! `max(created_at, first_seen)` rule. A relay that withholds a record
//! can only lengthen the delay. Records persist as JSON lines in one
//! append-only file, so the attested times survive a restart.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::keyset::KeysetRecord;
use crate::keyset_file::{append_line, read_complete};
use crate::recovery::{AnnexEntry, AnnexRecord, Seen};

/// A record the relay carries: a recovery annex record or a keyset
/// chain record (such as a guardian-set change or a recovery rotation).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "record",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum RelayedRecord {
    /// A request, approval or cancellation.
    Annex(AnnexRecord),
    /// A keyset chain record.
    Keyset(KeysetRecord),
}

impl RelayedRecord {
    /// The record's content hash.
    #[must_use]
    pub fn hash(&self) -> &str {
        match self {
            Self::Annex(record) => &record.hash,
            Self::Keyset(record) => &record.hash,
        }
    }

    /// Verifies the record's hash and signature.
    ///
    /// # Errors
    ///
    /// Fails when the record does not verify.
    pub fn verify(&self) -> Result<()> {
        match self {
            Self::Annex(record) => record.verify(),
            Self::Keyset(record) => record.verify(),
        }
    }

    /// The earliest time an honest relay can attest: a request's own
    /// `created_at`, and no floor for anything else.
    const fn floor(&self) -> u64 {
        match self {
            Self::Annex(AnnexRecord {
                entry: AnnexEntry::RecoveryRequest { created_at, .. },
                ..
            }) => *created_at,
            _ => 0,
        }
    }
}

/// A relayed record with the time the relay first saw it (unix seconds).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Relayed {
    /// When the relay first saw the record.
    pub first_seen: u64,
    /// The record.
    pub record: RelayedRecord,
}

/// What relaying one record did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Relay {
    /// The attested first-seen time, unchanged if the record was known.
    pub first_seen: u64,
    /// Whether the record was new to this relay, so its notifications
    /// are still owed.
    pub new: bool,
}

/// The relay's store: every record it has seen, in arrival order.
#[derive(Debug)]
pub struct RecoveryRelay {
    path: PathBuf,
    relayed: Vec<Relayed>,
    index: BTreeMap<String, usize>,
}

impl RecoveryRelay {
    /// Opens the relay store at `path`, which may not exist yet.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be read or holds a line that is not a
    /// verifying record.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let mut relay = Self {
            relayed: Vec::new(),
            index: BTreeMap::new(),
            path,
        };
        let text = read_complete(&relay.path)?;
        for (index, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let relayed: Relayed = serde_json::from_str(line).with_context(|| {
                format!(
                    "{} line {}: not a relayed record",
                    relay.path.display(),
                    index + 1
                )
            })?;
            relayed.record.verify().with_context(|| {
                format!(
                    "{} line {}: record does not verify",
                    relay.path.display(),
                    index + 1
                )
            })?;
            let floor = relayed.record.floor();
            if relayed.first_seen < floor {
                bail!(
                    "{} line {}: first_seen ({}) precedes record floor ({})",
                    relay.path.display(),
                    index + 1,
                    relayed.first_seen,
                    floor
                );
            }
            if let Some(&existing_index) = relay.index.get(relayed.record.hash()) {
                if relay.relayed[existing_index] != relayed {
                    bail!(
                        "{} line {}: conflicting duplicate record for hash {}",
                        relay.path.display(),
                        index + 1,
                        relayed.record.hash()
                    );
                }
                continue;
            }
            relay.remember(relayed);
        }
        Ok(relay)
    }

    /// Relays `record`, first seen at `now` unless the relay already
    /// holds it. A request is never attested before its `created_at`.
    ///
    /// # Errors
    ///
    /// Fails if the record does not verify or cannot be written.
    pub fn relay(&mut self, record: RelayedRecord, now: u64) -> Result<Relay> {
        record
            .verify()
            .context("refusing to relay a record that does not verify")?;
        if let Some(first_seen) = self.first_seen(record.hash()) {
            return Ok(Relay {
                first_seen,
                new: false,
            });
        }
        let relayed = Relayed {
            first_seen: now.max(record.floor()),
            record,
        };
        append_line(&self.path, &relayed)?;
        let first_seen = relayed.first_seen;
        self.remember(relayed);
        Ok(Relay {
            first_seen,
            new: true,
        })
    }

    /// When the relay first saw the record with this hash.
    #[must_use]
    pub fn first_seen(&self, hash: &str) -> Option<u64> {
        self.index.get(hash).map(|at| self.relayed[*at].first_seen)
    }

    /// Every annex record for `identity`, with its first-seen time.
    #[must_use]
    pub fn annex(&self, identity: &str) -> Vec<Seen<'_>> {
        self.relayed
            .iter()
            .filter_map(|relayed| match &relayed.record {
                RelayedRecord::Annex(record) if record.identity_id() == identity => Some(Seen {
                    record,
                    first_seen: relayed.first_seen,
                }),
                _ => None,
            })
            .collect()
    }

    /// The annex record with this hash, if the relay holds one.
    #[must_use]
    pub fn annex_record(&self, hash: &str) -> Option<&AnnexRecord> {
        match &self.relayed[*self.index.get(hash)?].record {
            RelayedRecord::Annex(record) => Some(record),
            RelayedRecord::Keyset(_) => None,
        }
    }

    /// The first-seen time of every keyset record, by hash.
    #[must_use]
    pub fn keyset_first_seen(&self) -> BTreeMap<String, u64> {
        self.relayed
            .iter()
            .filter(|relayed| matches!(relayed.record, RelayedRecord::Keyset(_)))
            .map(|relayed| (relayed.record.hash().to_owned(), relayed.first_seen))
            .collect()
    }

    /// Every keyset record the relay holds, in arrival order.
    pub fn keyset_records(&self) -> impl Iterator<Item = &KeysetRecord> {
        self.relayed
            .iter()
            .filter_map(|relayed| match &relayed.record {
                RelayedRecord::Keyset(record) => Some(record),
                RelayedRecord::Annex(_) => None,
            })
    }

    /// Keeps the first sighting of each hash.
    fn remember(&mut self, relayed: Relayed) {
        if self.index.contains_key(relayed.record.hash()) {
            return;
        }
        self.index
            .insert(relayed.record.hash().to_owned(), self.relayed.len());
        self.relayed.push(relayed);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use ed25519_dalek::SigningKey;
    use tempfile::tempdir;

    use super::*;

    fn hex_key(key: &SigningKey) -> String {
        key.verifying_key()
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn signed_request(created_at: u64) -> AnnexRecord {
        let admin = SigningKey::from_bytes(&[71; 32]);
        let device = SigningKey::from_bytes(&[72; 32]);
        let identity = "a".repeat(64);
        let head = "b".repeat(64);
        AnnexRecord::sign(
            &admin,
            head.clone(),
            AnnexEntry::RecoveryRequest {
                identity_id: identity,
                keyset_head_hash: head,
                successor_admin_key: hex_key(&admin),
                successor_device_key: hex_key(&device),
                created_at,
                reason: "offline replay hardening test".to_owned(),
            },
        )
        .unwrap()
    }

    #[test]
    fn open_rejects_persisted_request_backdated_before_created_at() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("relay-backdated.jsonl");
        let request = signed_request(500);
        let tampered = Relayed {
            first_seen: 499,
            record: RelayedRecord::Annex(request),
        };
        let line = serde_json::to_string(&tampered).unwrap();
        std::fs::write(&path, format!("{line}\n")).unwrap();

        assert!(
            RecoveryRelay::open(&path).is_err(),
            "open must reject a persisted RecoveryRequest with first_seen < created_at"
        );
    }

    #[test]
    fn open_rejects_conflicting_duplicate_first_seen_for_same_hash() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("relay-dup-conflict.jsonl");
        let request = signed_request(500);
        let first = Relayed {
            first_seen: 600,
            record: RelayedRecord::Annex(request.clone()),
        };
        let conflicting = Relayed {
            first_seen: 550,
            record: RelayedRecord::Annex(request),
        };
        let content = format!(
            "{}\n{}\n",
            serde_json::to_string(&first).unwrap(),
            serde_json::to_string(&conflicting).unwrap()
        );
        std::fs::write(&path, content).unwrap();

        assert!(
            RecoveryRelay::open(&path).is_err(),
            "open must reject conflicting duplicate first_seen entries for the same hash"
        );
    }

    #[test]
    fn open_accepts_valid_persisted_request_at_or_after_created_at() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("relay-valid.jsonl");
        let request = signed_request(500);
        let hash = request.hash.clone();
        let valid = Relayed {
            first_seen: 500,
            record: RelayedRecord::Annex(request),
        };
        let line = serde_json::to_string(&valid).unwrap();
        std::fs::write(&path, format!("{line}\n")).unwrap();

        let relay = RecoveryRelay::open(&path).unwrap();
        assert_eq!(relay.first_seen(&hash), Some(500));
    }

    #[test]
    fn open_rejects_persisted_relayed_line_with_unknown_fields() {
        let dir = tempdir().unwrap();
        let request = signed_request(500);
        let valid = Relayed {
            first_seen: 500,
            record: RelayedRecord::Annex(request),
        };

        let mut outer = serde_json::to_value(&valid).unwrap();
        outer
            .as_object_mut()
            .unwrap()
            .insert("override_delay".to_owned(), serde_json::json!(0));
        let outer_err = serde_json::from_value::<Relayed>(outer.clone()).unwrap_err();
        assert!(
            outer_err.to_string().contains("unknown field"),
            "{outer_err}"
        );

        let outer_path = dir.path().join("relay-unknown-outer.jsonl");
        std::fs::write(
            &outer_path,
            format!(
                "{outer}
"
            ),
        )
        .unwrap();
        assert!(
            RecoveryRelay::open(&outer_path).is_err(),
            "open must reject a persisted Relayed line carrying unknown outer fields"
        );

        let mut inner = serde_json::to_value(&valid).unwrap();
        inner["record"]
            .as_object_mut()
            .unwrap()
            .insert("extra_tag".to_owned(), serde_json::json!("bypass"));
        let inner_err = serde_json::from_value::<Relayed>(inner.clone()).unwrap_err();
        // Runtime adjudication (lane C r2): on current main the adjacently
        // tagged record rejects the injected key with serde's tag/content
        // error ("invalid value: string "extra_tag", expected "kind" or
        // "record"") rather than an "unknown field" message; the contract
        // under test is the rejection itself.
        assert!(
            inner_err.to_string().contains("unknown field")
                || inner_err.to_string().contains("extra_tag"),
            "{inner_err}"
        );

        let inner_path = dir.path().join("relay-unknown-inner.jsonl");
        std::fs::write(
            &inner_path,
            format!(
                "{inner}
"
            ),
        )
        .unwrap();
        assert!(
            RecoveryRelay::open(&inner_path).is_err(),
            "open must reject a persisted RelayedRecord carrying unknown fields"
        );
    }

    #[test]
    fn serde_rejects_unknown_fields_on_relayed_records() {
        let request = signed_request(500);
        let valid = Relayed {
            first_seen: 500,
            record: RelayedRecord::Annex(request),
        };

        let mut relayed_val = serde_json::to_value(&valid).unwrap();
        relayed_val
            .as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<Relayed>(relayed_val).is_err());

        let mut record_val = serde_json::to_value(&valid.record).unwrap();
        record_val
            .as_object_mut()
            .unwrap()
            .insert("extra_tag".to_owned(), serde_json::json!("bypass"));
        assert!(serde_json::from_value::<RelayedRecord>(record_val).is_err());
    }
}
