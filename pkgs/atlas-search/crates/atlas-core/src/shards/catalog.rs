//! Committed-catalog visibility gate: the read side of design #6057
//! §6.3 ("Prepare/commit visibility protocol"), implemented for issue
//! #12406.
//!
//! Physical shard enumeration ([`crate::shards::discover`]) is candidate
//! discovery only: a shard that exists is not automatically searchable.
//! A [`CommittedCatalog`] is the tier's active generation commit point:
//! discovery pinned to a catalog serves exactly the committed manifest
//! list, and refuses anything else. Fail-closed rules (both enforced
//! before any vector scan runs):
//!
//! * a physical shard absent from the catalog is never probed and never
//!   served (incomplete prepare stays invisible);
//! * a committed shard missing from the listing is reported, never
//!   silently skipped (a search must not quietly cover fewer shards
//!   than the committed generation names);
//! * a manifest disagreeing with its committed entry (`expected_chunks`
//!   or `embedding_model`) is refused (reconciliation in §6.4 must
//!   quarantine the mismatch first).
//!
//! Guarantees (design §8, items 9 and 10): no corpus text is read (the
//! only manifest keys compared are counts and model identity); nothing
//! here writes to any shard; the catalog snapshot id hashes the
//! committed generation, never live mutable row counts.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::Tier;

/// Format marker for a serialized committed catalog.
pub const CATALOG_FORMAT: &str = "atlas-committed-catalog/v1";

/// One shard publication a catalog generation commits to. Identity is
/// the shard name; `expected_chunks` and `embedding_model` pin the
/// manifest the fan-out must observe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommittedShard {
    pub name: String,
    pub tier: Tier,
    pub topic: String,
    pub part: u32,
    pub expected_chunks: Option<u64>,
    pub embedding_model: Option<String>,
}

/// A tier's active generation: the single visibility point. Discovery
/// pinned to this generation serves exactly these shards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommittedCatalog {
    pub format: String,
    pub generation: u64,
    pub shards: Vec<CommittedShard>,
}

impl CommittedCatalog {
    /// An empty generation (nothing committed yet: nothing is
    /// searchable through the gate).
    pub fn empty(generation: u64) -> CommittedCatalog {
        CommittedCatalog {
            format: CATALOG_FORMAT.to_string(),
            generation,
            shards: Vec::new(),
        }
    }

    /// The committed entry for `name`, if this generation publishes it.
    pub fn lookup(&self, name: &str) -> Option<&CommittedShard> {
        self.shards.iter().find(|s| s.name == name)
    }

    /// Canonical text of the committed manifest set: sorted
    /// `name tier expected_chunks embedding_model` lines. Sorted so
    /// entry order never moves the snapshot id.
    pub fn snapshot_material(&self) -> String {
        let mut by_name: BTreeMap<&str, &CommittedShard> = BTreeMap::new();
        for s in &self.shards {
            by_name.entry(s.name.as_str()).or_insert(s);
        }
        by_name
            .values()
            .map(|s| {
                format!(
                    "{}\t{}\t{}\t{}",
                    escape_snapshot_field(&s.name),
                    s.tier,
                    s.expected_chunks
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "-".to_string()),
                    escape_snapshot_field(s.embedding_model.as_deref().unwrap_or("-"))
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Hex sha256 over the format marker, the generation, and the
    /// committed manifest material. A live fan-out pins this id at
    /// query start (design §6.3 "Read"); result-cache keying must
    /// consume it rather than independently observing in-progress
    /// writes.
    pub fn snapshot_id(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.format.as_bytes());
        h.update([0]);
        h.update(self.generation.to_le_bytes());
        h.update([0]);
        h.update(self.snapshot_material().as_bytes());
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// Escape field and record delimiters (`\`, `\t`, `\n`, `\r`) so
/// untrusted shard names or model identifiers cannot forge or collide
/// rows in `snapshot_material`. Normal identifiers without control
/// characters or backslashes remain byte-identical.
fn escape_snapshot_field(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shard(name: &str, chunks: Option<u64>, model: Option<&str>) -> CommittedShard {
        CommittedShard {
            name: name.to_string(),
            tier: Tier::Internal,
            topic: "docs".to_string(),
            part: 0,
            expected_chunks: chunks,
            embedding_model: model.map(str::to_string),
        }
    }

    #[test]
    fn duplicate_shard_name_matches_lookup_semantics() {
        let first = shard("atlas-core-internal-docs-00", Some(100), Some("model-a"));
        let shadow = shard("atlas-core-internal-docs-00", Some(999), Some("model-b"));
        let with_dup = CommittedCatalog {
            format: CATALOG_FORMAT.to_string(),
            generation: 7,
            shards: vec![first.clone(), shadow],
        };
        let canonical = CommittedCatalog {
            format: CATALOG_FORMAT.to_string(),
            generation: 7,
            shards: vec![first],
        };
        assert_eq!(
            with_dup.lookup("atlas-core-internal-docs-00").and_then(|s| s.expected_chunks),
            Some(100)
        );
        assert_eq!(with_dup.snapshot_material(), canonical.snapshot_material());
        assert_eq!(with_dup.snapshot_id(), canonical.snapshot_id());
    }

    #[test]
    fn format_tampering_changes_snapshot_id() {
        let valid = CommittedCatalog {
            format: CATALOG_FORMAT.to_string(),
            generation: 3,
            shards: vec![shard("atlas-core-internal-docs-00", Some(42), Some("m1"))],
        };
        let mut tampered = valid.clone();
        tampered.format = "atlas-committed-catalog/v999".to_string();
        assert_ne!(valid.snapshot_id(), tampered.snapshot_id());
    }

    #[test]
    fn control_char_injection_cannot_collide_snapshot_id() {
        let injected = CommittedCatalog {
            format: CATALOG_FORMAT.to_string(),
            generation: 5,
            shards: vec![shard(
                "a",
                Some(1),
                Some("m1\nb\tinternal\t2\tm2"),
            )],
        };
        let two_shards = CommittedCatalog {
            format: CATALOG_FORMAT.to_string(),
            generation: 5,
            shards: vec![
                shard("a", Some(1), Some("m1")),
                shard("b", Some(2), Some("m2")),
            ],
        };
        assert_ne!(injected.snapshot_material(), two_shards.snapshot_material());
        assert_ne!(injected.snapshot_id(), two_shards.snapshot_id());
    }
}
