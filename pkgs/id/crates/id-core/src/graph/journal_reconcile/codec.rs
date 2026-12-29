//! Closed canonical CBOR codec helpers for [`super`].
//!
//! Enforces closed text-keyed CBOR maps, omission of `None` optionals (rejecting
//! explicit CBOR `null`), strictly ascending sorted sets/approvals arrays, and
//! `RawBlake3_256` identifier profiles.

use std::collections::{BTreeMap, BTreeSet};

use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};
use crate::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use crate::signed_envelope::{EnvelopeId, LogicalGraphId};

use super::super::journal::{
    JournalForkProof, JournalMode, JournalScope, MAX_WRITER_SET_SIZE, WriterSetSpec,
};
use super::{
    AffectedGraphSummary, BranchEntryDigest, BranchSummary, DivergingEntryInfo, ForkBranchSelector,
    ForkInspectionReport, JOURNAL_RECONCILE_WIRE_VERSION, MAX_RESOLUTION_APPROVERS, PayloadKindTag,
    ReconcileError, ResolutionApproval, SideBySideEntryDiff, validate_fork_proof,
    verify_reconcile_public_key,
};

/// Validated view over a closed canonical CBOR text-keyed map.
pub(crate) struct CborFields {
    entries: BTreeMap<String, Value>,
}

impl CborFields {
    /// Decode `bytes` via [`decode_canonical`] and require a closed text-keyed map.
    pub(crate) fn decode_closed(
        bytes: &[u8],
        allowed_keys: &[&str],
    ) -> Result<Self, ReconcileError> {
        let value = decode_canonical(bytes).map_err(ReconcileError::Cbor)?;
        Self::from_value(value, allowed_keys)
    }

    /// Validate an already-decoded [`Value`] as a closed text-keyed map.
    pub(crate) fn from_value(value: Value, allowed_keys: &[&str]) -> Result<Self, ReconcileError> {
        let Value::Map(pairs) = value else {
            return Err(ReconcileError::InvalidField {
                field: "root",
                detail: "expected canonical CBOR map".to_owned(),
            });
        };
        let mut entries = BTreeMap::new();
        for (key, val) in pairs {
            let Value::Text(name) = key else {
                return Err(ReconcileError::InvalidField {
                    field: "map_key",
                    detail: "map keys must be UTF-8 text strings".to_owned(),
                });
            };
            if !allowed_keys.contains(&name.as_str()) {
                return Err(ReconcileError::UnknownField { field: name });
            }
            if entries.insert(name.clone(), val).is_some() {
                return Err(ReconcileError::InvalidField {
                    field: "map_key",
                    detail: format!("duplicate key `{name}`"),
                });
            }
        }
        Ok(Self { entries })
    }

    /// Extract a required `u64` (`Value::UInt`) field.
    pub(crate) fn req_u64(&mut self, field: &'static str) -> Result<u64, ReconcileError> {
        match self.entries.remove(field) {
            Some(Value::UInt(v)) => Ok(v),
            Some(_) => Err(ReconcileError::InvalidField {
                field,
                detail: "expected unsigned integer".to_owned(),
            }),
            None => Err(ReconcileError::MissingField { field }),
        }
    }

    /// Extract a required `bool` (`Value::Bool`) field.
    pub(crate) fn req_bool(&mut self, field: &'static str) -> Result<bool, ReconcileError> {
        match self.entries.remove(field) {
            Some(Value::Bool(v)) => Ok(v),
            Some(_) => Err(ReconcileError::InvalidField {
                field,
                detail: "expected boolean".to_owned(),
            }),
            None => Err(ReconcileError::MissingField { field }),
        }
    }

    /// Extract a required UTF-8 text (`Value::Text`) field.
    pub(crate) fn req_text(&mut self, field: &'static str) -> Result<String, ReconcileError> {
        match self.entries.remove(field) {
            Some(Value::Text(s)) => Ok(s),
            Some(_) => Err(ReconcileError::InvalidField {
                field,
                detail: "expected UTF-8 text string".to_owned(),
            }),
            None => Err(ReconcileError::MissingField { field }),
        }
    }

    /// Extract a required fixed-length byte array (`Value::Bytes`).
    pub(crate) fn req_bytes<const N: usize>(
        &mut self,
        field: &'static str,
    ) -> Result<[u8; N], ReconcileError> {
        match self.entries.remove(field) {
            Some(Value::Bytes(bytes)) => {
                let len = bytes.len();
                bytes
                    .try_into()
                    .map_err(|_err| ReconcileError::InvalidField {
                        field,
                        detail: format!("expected {N} bytes, got {len}"),
                    })
            }
            Some(_) => Err(ReconcileError::InvalidField {
                field,
                detail: format!("expected {N}-byte CBOR byte string"),
            }),
            None => Err(ReconcileError::MissingField { field }),
        }
    }

    /// Extract an optional fixed-length byte array; omitted when absent and
    /// fails closed on explicit `null` or wrong type.
    pub(crate) fn opt_bytes<const N: usize>(
        &mut self,
        field: &'static str,
    ) -> Result<Option<[u8; N]>, ReconcileError> {
        match self.entries.remove(field) {
            None => Ok(None),
            Some(Value::Bytes(bytes)) => {
                let len = bytes.len();
                let arr: [u8; N] =
                    bytes
                        .try_into()
                        .map_err(|_err| ReconcileError::InvalidField {
                            field,
                            detail: format!("expected {N} bytes, got {len}"),
                        })?;
                Ok(Some(arr))
            }
            Some(_) => Err(ReconcileError::InvalidField {
                field,
                detail: format!(
                    "expected {N}-byte CBOR byte string when present (null is forbidden)"
                ),
            }),
        }
    }

    /// Extract a required nested [`Value`].
    pub(crate) fn req_value(&mut self, field: &'static str) -> Result<Value, ReconcileError> {
        self.entries
            .remove(field)
            .ok_or(ReconcileError::MissingField { field })
    }

    /// Extract an optional nested [`Value`], failing closed on explicit CBOR `null`.
    pub(crate) fn opt_value(
        &mut self,
        field: &'static str,
    ) -> Result<Option<Value>, ReconcileError> {
        match self.entries.remove(field) {
            None => Ok(None),
            Some(Value::Null) => Err(ReconcileError::InvalidField {
                field,
                detail: "optional field must be omitted when None (null is forbidden)".to_owned(),
            }),
            Some(v) => Ok(Some(v)),
        }
    }

    /// Extract a required CBOR array (`Value::Array`).
    pub(crate) fn req_array(&mut self, field: &'static str) -> Result<Vec<Value>, ReconcileError> {
        match self.entries.remove(field) {
            Some(Value::Array(items)) => Ok(items),
            Some(_) => Err(ReconcileError::InvalidField {
                field,
                detail: "expected CBOR array".to_owned(),
            }),
            None => Err(ReconcileError::MissingField { field }),
        }
    }

    /// Verify that no unconsumed keys remain.
    pub(crate) fn finish(self) -> Result<(), ReconcileError> {
        if let Some((field, _)) = self.entries.into_iter().next() {
            return Err(ReconcileError::UnknownField { field });
        }
        Ok(())
    }
}

/// Build a canonical CBOR [`Value::Map`] from static key names.
pub(crate) fn cbor_map(entries: Vec<(&str, Value)>) -> Value {
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (Value::Text(k.to_owned()), v))
            .collect(),
    )
}

/// Encode static-keyed entries as canonical CBOR bytes.
pub(crate) fn encode_cbor_map(entries: Vec<(&str, Value)>) -> Result<Vec<u8>, ReconcileError> {
    encode_canonical(&cbor_map(entries)).map_err(ReconcileError::Cbor)
}

/// Validate a bounded, non-blank, NUL- and control-character-free UTF-8 label.
pub(crate) fn check_bounded_label(
    value: &str,
    field: &'static str,
    max_bytes: usize,
) -> Result<(), ReconcileError> {
    if value.trim().is_empty() {
        return Err(ReconcileError::InvalidField {
            field,
            detail: "must be non-empty and not whitespace-only".to_owned(),
        });
    }
    if value.len() > max_bytes {
        return Err(ReconcileError::InvalidField {
            field,
            detail: format!("byte length {} exceeds limit {max_bytes}", value.len()),
        });
    }
    if value.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(ReconcileError::InvalidField {
            field,
            detail: "must not contain NUL or ASCII control characters".to_owned(),
        });
    }
    Ok(())
}

/// Verify an [`EnvelopeId`] uses `HashProfile::RawBlake3_256`.
pub(crate) fn check_raw_blake3_id(
    id: &EnvelopeId,
    field: &'static str,
) -> Result<(), ReconcileError> {
    if id.content_id().profile() != HashProfile::RawBlake3_256 {
        return Err(ReconcileError::InvalidField {
            field,
            detail: "must use raw-blake3-256 profile".to_owned(),
        });
    }
    Ok(())
}

/// Construct a `RawBlake3_256` [`EnvelopeId`] from raw 32-byte digest bytes.
pub(crate) const fn envelope_id_from_bytes(bytes: [u8; DIGEST_BYTES]) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, bytes))
}

/// Construct a [`LogicalGraphId`] from raw 32-byte address bytes.
pub(crate) const fn graph_id_from_bytes(bytes: [u8; DIGEST_BYTES]) -> LogicalGraphId {
    LogicalGraphId::new(bytes)
}

/// Canonical wire string for [`JournalMode`].
pub(crate) const fn mode_as_str(mode: JournalMode) -> &'static str {
    match mode {
        JournalMode::StrictChain => "strict_chain",
        JournalMode::CausalDag => "causal_dag",
    }
}

/// Parse canonical wire string for [`JournalMode`].
pub(crate) fn mode_from_str(s: &str) -> Result<JournalMode, ReconcileError> {
    match s {
        "strict_chain" => Ok(JournalMode::StrictChain),
        "causal_dag" => Ok(JournalMode::CausalDag),
        other => Err(ReconcileError::InvalidField {
            field: "mode",
            detail: format!("unknown journal mode `{other}`"),
        }),
    }
}

/// Encode a validated [`JournalForkProof`] as a closed canonical CBOR [`Value`].
pub(crate) fn fork_proof_to_cbor(proof: &JournalForkProof) -> Result<Value, ReconcileError> {
    validate_fork_proof(proof)?;
    Ok(cbor_map(vec![
        (
            "journal_id",
            Value::Bytes(proof.journal_id.content_id().digest().to_vec()),
        ),
        ("signer", Value::Bytes(proof.signer.to_vec())),
        ("seq", Value::UInt(proof.seq)),
        (
            "entry_a",
            Value::Bytes(proof.entry_a.content_id().digest().to_vec()),
        ),
        (
            "entry_b",
            Value::Bytes(proof.entry_b.content_id().digest().to_vec()),
        ),
    ]))
}

/// Encode a validated [`JournalForkProof`] as canonical CBOR bytes.
pub(crate) fn encode_fork_proof_bytes(proof: &JournalForkProof) -> Result<Vec<u8>, ReconcileError> {
    encode_canonical(&fork_proof_to_cbor(proof)?).map_err(ReconcileError::Cbor)
}

/// Decode and validate a [`JournalForkProof`] from a closed CBOR [`Value`].
pub(crate) fn fork_proof_from_cbor(value: Value) -> Result<JournalForkProof, ReconcileError> {
    let mut fields = CborFields::from_value(
        value,
        &["journal_id", "signer", "seq", "entry_a", "entry_b"],
    )?;
    let journal_id = envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("journal_id")?);
    let signer = fields.req_bytes::<32>("signer")?;
    let seq = fields.req_u64("seq")?;
    let entry_a = envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("entry_a")?);
    let entry_b = envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("entry_b")?);
    fields.finish()?;
    let proof = JournalForkProof {
        journal_id,
        signer,
        seq,
        entry_a,
        entry_b,
    };
    validate_fork_proof(&proof)?;
    Ok(proof)
}

fn check_scope_field(value: &str, field: &'static str) -> Result<(), ReconcileError> {
    if value.trim().is_empty() || value.len() > 256 {
        return Err(ReconcileError::InvalidField {
            field,
            detail: "scope identifier must be 1..=256 non-blank bytes".to_owned(),
        });
    }
    Ok(())
}

/// Encode a validated [`JournalScope`] matching `id.journal.genesis/v1` verbatim.
pub(crate) fn encode_journal_scope_bytes(scope: &JournalScope) -> Result<Vec<u8>, ReconcileError> {
    let val = match scope {
        JournalScope::WorldRun { world_id, run_id } => {
            check_scope_field(world_id, "scope.world_id")?;
            check_scope_field(run_id, "scope.run_id")?;
            cbor_map(vec![
                ("kind", Value::Text("world_run".to_owned())),
                ("world_id", Value::Text(world_id.clone())),
                ("run_id", Value::Text(run_id.clone())),
            ])
        }
        JournalScope::User { account_id, app_id } => {
            check_scope_field(account_id, "scope.account_id")?;
            check_scope_field(app_id, "scope.app_id")?;
            cbor_map(vec![
                ("kind", Value::Text("user".to_owned())),
                ("account_id", Value::Text(account_id.clone())),
                ("app_id", Value::Text(app_id.clone())),
            ])
        }
        JournalScope::Session { session_id } => {
            check_scope_field(session_id, "scope.session_id")?;
            cbor_map(vec![
                ("kind", Value::Text("session".to_owned())),
                ("session_id", Value::Text(session_id.clone())),
            ])
        }
        JournalScope::Composite {
            world_id,
            user_id,
            session_id,
        } => {
            check_scope_field(world_id, "scope.world_id")?;
            check_scope_field(user_id, "scope.user_id")?;
            check_scope_field(session_id, "scope.session_id")?;
            cbor_map(vec![
                ("kind", Value::Text("composite".to_owned())),
                ("world_id", Value::Text(world_id.clone())),
                ("user_id", Value::Text(user_id.clone())),
                ("session_id", Value::Text(session_id.clone())),
            ])
        }
    };
    encode_canonical(&val).map_err(ReconcileError::Cbor)
}

/// Encode a [`WriterSetSpec`] as a closed canonical CBOR map (`writers` sorted ascending).
pub(crate) fn writer_set_to_cbor(ws: &WriterSetSpec) -> Result<Value, ReconcileError> {
    validate_writer_set_intrinsic(ws, "replacement_writer_set")?;
    Ok(cbor_map(vec![
        ("epoch", Value::UInt(ws.epoch)),
        (
            "writers",
            Value::Array(
                ws.writers
                    .iter()
                    .map(|k| Value::Bytes(k.to_vec()))
                    .collect(),
            ),
        ),
    ]))
}

/// Decode a closed canonical CBOR [`WriterSetSpec`] rejecting unsorted or duplicate writers.
pub(crate) fn writer_set_from_cbor(
    value: Value,
    field: &'static str,
) -> Result<WriterSetSpec, ReconcileError> {
    let mut fields = CborFields::from_value(value, &["epoch", "writers"])?;
    let epoch = fields.req_u64("epoch")?;
    let raw_writers = fields.req_array("writers")?;
    fields.finish()?;

    if raw_writers.is_empty() || raw_writers.len() > MAX_WRITER_SET_SIZE {
        return Err(ReconcileError::InvalidField {
            field,
            detail: format!("writer count must be 1..={MAX_WRITER_SET_SIZE}"),
        });
    }

    let mut writers = BTreeSet::new();
    let mut prev_key: Option<[u8; 32]> = None;
    for item in raw_writers {
        let Value::Bytes(bytes) = item else {
            return Err(ReconcileError::InvalidField {
                field,
                detail: "writer key must be a 32-byte CBOR byte string".to_owned(),
            });
        };
        let len = bytes.len();
        let key: [u8; 32] = bytes
            .try_into()
            .map_err(|_err| ReconcileError::InvalidField {
                field,
                detail: format!("writer key must be 32 bytes, got {len}"),
            })?;
        if let Some(prev) = prev_key {
            if key == prev {
                return Err(ReconcileError::InvalidField {
                    field,
                    detail: "duplicate writer key".to_owned(),
                });
            }
            if key < prev {
                return Err(ReconcileError::InvalidField {
                    field,
                    detail: "writer keys must be sorted strictly ascending".to_owned(),
                });
            }
        }
        writers.insert(key);
        prev_key = Some(key);
    }

    let ws = WriterSetSpec { epoch, writers };
    validate_writer_set_intrinsic(&ws, field)?;
    Ok(ws)
}

/// Validate intrinsic [`WriterSetSpec`] bounds and torsion-free Ed25519 keys.
pub(crate) fn validate_writer_set_intrinsic(
    ws: &WriterSetSpec,
    field: &'static str,
) -> Result<(), ReconcileError> {
    if ws.writers.is_empty() || ws.writers.len() > MAX_WRITER_SET_SIZE {
        return Err(ReconcileError::InvalidField {
            field,
            detail: format!("writer count must be 1..={MAX_WRITER_SET_SIZE}"),
        });
    }
    for key in &ws.writers {
        verify_reconcile_public_key(key, field)?;
    }
    Ok(())
}

/// Encode [`ResolutionApproval`] signatures sorted strictly ascending by key.
pub(crate) fn approvals_to_cbor(approvals: &[ResolutionApproval]) -> Result<Value, ReconcileError> {
    if approvals.len() > MAX_RESOLUTION_APPROVERS {
        return Err(ReconcileError::InvalidField {
            field: "approvals",
            detail: format!(
                "approvals count {} exceeds maximum {MAX_RESOLUTION_APPROVERS}",
                approvals.len()
            ),
        });
    }
    let mut sorted = approvals.to_vec();
    sorted.sort_by_key(|a| a.key);
    let mut seen = BTreeSet::new();
    let mut items = Vec::with_capacity(sorted.len());
    for approval in sorted {
        if !seen.insert(approval.key) {
            return Err(ReconcileError::DuplicateApprover);
        }
        items.push(cbor_map(vec![
            ("key", Value::Bytes(approval.key.to_vec())),
            ("signature", Value::Bytes(approval.signature.to_vec())),
        ]));
    }
    Ok(Value::Array(items))
}

/// Decode a strictly sorted, duplicate-free array of [`ResolutionApproval`].
pub(crate) fn approvals_from_cbor(
    items: Vec<Value>,
) -> Result<Vec<ResolutionApproval>, ReconcileError> {
    if items.len() > MAX_RESOLUTION_APPROVERS {
        return Err(ReconcileError::InvalidField {
            field: "approvals",
            detail: format!(
                "approvals count {} exceeds maximum {MAX_RESOLUTION_APPROVERS}",
                items.len()
            ),
        });
    }
    let mut out = Vec::with_capacity(items.len());
    let mut prev_key: Option<[u8; 32]> = None;
    for item in items {
        let mut fields = CborFields::from_value(item, &["key", "signature"])?;
        let key = fields.req_bytes::<32>("key")?;
        let signature = fields.req_bytes::<64>("signature")?;
        fields.finish()?;
        if let Some(prev) = prev_key {
            if key == prev {
                return Err(ReconcileError::DuplicateApprover);
            }
            if key < prev {
                return Err(ReconcileError::InvalidField {
                    field: "approvals",
                    detail: "approvals must be sorted strictly ascending by key".to_owned(),
                });
            }
        }
        prev_key = Some(key);
        out.push(ResolutionApproval { key, signature });
    }
    Ok(out)
}

/// Decode a strictly sorted, unique array of 32-byte `RawBlake3_256` [`EnvelopeId`]s.
pub(crate) fn decode_sorted_envelope_vec(
    items: Vec<Value>,
    field: &'static str,
) -> Result<Vec<EnvelopeId>, ReconcileError> {
    let mut out = Vec::with_capacity(items.len());
    let mut prev: Option<[u8; DIGEST_BYTES]> = None;
    for item in items {
        let Value::Bytes(bytes) = item else {
            return Err(ReconcileError::InvalidField {
                field,
                detail: "expected 32-byte CBOR byte string".to_owned(),
            });
        };
        let len = bytes.len();
        let arr: [u8; DIGEST_BYTES] =
            bytes
                .try_into()
                .map_err(|_err| ReconcileError::InvalidField {
                    field,
                    detail: format!("expected {DIGEST_BYTES} bytes, got {len}"),
                })?;
        if let Some(p) = prev {
            if arr == p {
                return Err(ReconcileError::InvalidField {
                    field,
                    detail: "duplicate envelope ID in sorted list".to_owned(),
                });
            }
            if arr < p {
                return Err(ReconcileError::InvalidField {
                    field,
                    detail: "envelope IDs must be sorted strictly ascending".to_owned(),
                });
            }
        }
        out.push(envelope_id_from_bytes(arr));
        prev = Some(arr);
    }
    Ok(out)
}

/// Decode a strictly sorted, unique array of 32-byte [`LogicalGraphId`]s.
pub(crate) fn decode_sorted_graph_vec(
    items: Vec<Value>,
    field: &'static str,
) -> Result<Vec<LogicalGraphId>, ReconcileError> {
    let mut out = Vec::with_capacity(items.len());
    let mut prev: Option<[u8; DIGEST_BYTES]> = None;
    for item in items {
        let Value::Bytes(bytes) = item else {
            return Err(ReconcileError::InvalidField {
                field,
                detail: "expected 32-byte CBOR byte string".to_owned(),
            });
        };
        let len = bytes.len();
        let arr: [u8; DIGEST_BYTES] =
            bytes
                .try_into()
                .map_err(|_err| ReconcileError::InvalidField {
                    field,
                    detail: format!("expected {DIGEST_BYTES} bytes, got {len}"),
                })?;
        if let Some(p) = prev {
            if arr == p {
                return Err(ReconcileError::InvalidField {
                    field,
                    detail: "duplicate graph ID in sorted list".to_owned(),
                });
            }
            if arr < p {
                return Err(ReconcileError::InvalidField {
                    field,
                    detail: "graph IDs must be sorted strictly ascending".to_owned(),
                });
            }
        }
        out.push(graph_id_from_bytes(arr));
        prev = Some(arr);
    }
    Ok(out)
}

/// Decode a strictly sorted, unique array of 32-byte Ed25519 public keys.
pub(crate) fn decode_sorted_key_set(
    items: Vec<Value>,
    field: &'static str,
) -> Result<BTreeSet<[u8; 32]>, ReconcileError> {
    let mut out = BTreeSet::new();
    let mut prev: Option<[u8; 32]> = None;
    for item in items {
        let Value::Bytes(bytes) = item else {
            return Err(ReconcileError::InvalidField {
                field,
                detail: "expected 32-byte Ed25519 key".to_owned(),
            });
        };
        let len = bytes.len();
        let arr: [u8; 32] = bytes
            .try_into()
            .map_err(|_err| ReconcileError::InvalidField {
                field,
                detail: format!("expected 32 bytes, got {len}"),
            })?;
        if let Some(p) = prev {
            if arr == p {
                return Err(ReconcileError::InvalidField {
                    field,
                    detail: "duplicate key in sorted set".to_owned(),
                });
            }
            if arr < p {
                return Err(ReconcileError::InvalidField {
                    field,
                    detail: "keys must be sorted strictly ascending".to_owned(),
                });
            }
        }
        verify_reconcile_public_key(&arr, field)?;
        out.insert(arr);
        prev = Some(arr);
    }
    Ok(out)
}

const DIVERGING_ENTRY_KEYS: &[&str] = &[
    "entry_id",
    "seq",
    "signer_key",
    "payload_kind",
    "payload_digest",
    "payload_byte_len",
    "referenced_blob_id",
];

const SIDE_BY_SIDE_DIFF_KEYS: &[&str] = &["seq", "entry_a", "entry_b", "payloads_identical"];

const BRANCH_ENTRY_DIGEST_KEYS: &[&str] = &["seq", "entry_id", "signer_key", "payload_digest"];

const BRANCH_SUMMARY_KEYS: &[&str] = &[
    "selector",
    "head_seq",
    "head_entry_id",
    "entry_count",
    "branch_digest",
    "entries",
];

const AFFECTED_SUMMARY_KEYS: &[&str] = &[
    "total_diverging_entries",
    "branch_a_entry_count",
    "branch_b_entry_count",
    "distinct_payload_digests",
    "affected_blob_refs",
    "affected_graphs",
    "affected_signers",
];

const FORK_REPORT_KEYS: &[&str] = &[
    "v",
    "journal_id",
    "mode",
    "fork_proof",
    "fork_proof_digest",
    "equivocating_writer_key",
    "common_ancestor_seq",
    "common_ancestor_id",
    "branch_a",
    "branch_b",
    "diverging_diffs",
    "affected_summary",
];

impl DivergingEntryInfo {
    pub(crate) fn to_value(&self) -> Result<Value, ReconcileError> {
        self.validate()?;
        let mut entries = vec![
            (
                "entry_id",
                Value::Bytes(self.entry_id.content_id().digest().to_vec()),
            ),
            ("seq", Value::UInt(self.seq)),
            ("signer_key", Value::Bytes(self.signer_key.to_vec())),
            (
                "payload_kind",
                Value::Text(self.payload_kind.as_str().to_owned()),
            ),
            ("payload_digest", Value::Bytes(self.payload_digest.to_vec())),
            ("payload_byte_len", Value::UInt(self.payload_byte_len)),
        ];
        if let Some(blob_id) = self.referenced_blob_id {
            entries.push((
                "referenced_blob_id",
                Value::Bytes(blob_id.content_id().digest().to_vec()),
            ));
        }
        Ok(cbor_map(entries))
    }

    pub(crate) fn from_value(value: Value) -> Result<Self, ReconcileError> {
        let mut fields = CborFields::from_value(value, DIVERGING_ENTRY_KEYS)?;
        let entry_id = envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("entry_id")?);
        let seq = fields.req_u64("seq")?;
        let signer_key = fields.req_bytes::<32>("signer_key")?;
        let payload_kind = PayloadKindTag::parse(&fields.req_text("payload_kind")?)?;
        let payload_digest = fields.req_bytes::<DIGEST_BYTES>("payload_digest")?;
        let payload_byte_len = fields.req_u64("payload_byte_len")?;
        let referenced_blob_id = fields
            .opt_bytes::<DIGEST_BYTES>("referenced_blob_id")?
            .map(envelope_id_from_bytes);
        fields.finish()?;
        let info = Self {
            entry_id,
            seq,
            signer_key,
            payload_kind,
            payload_digest,
            payload_byte_len,
            referenced_blob_id,
        };
        info.validate()?;
        Ok(info)
    }
}

impl SideBySideEntryDiff {
    pub(crate) fn to_value(&self) -> Result<Value, ReconcileError> {
        self.validate()?;
        let mut entries = vec![
            ("seq", Value::UInt(self.seq)),
            ("payloads_identical", Value::Bool(self.payloads_identical)),
        ];
        if let Some(a) = &self.entry_a {
            entries.push(("entry_a", a.to_value()?));
        }
        if let Some(b) = &self.entry_b {
            entries.push(("entry_b", b.to_value()?));
        }
        Ok(cbor_map(entries))
    }

    pub(crate) fn from_value(value: Value) -> Result<Self, ReconcileError> {
        let mut fields = CborFields::from_value(value, SIDE_BY_SIDE_DIFF_KEYS)?;
        let seq = fields.req_u64("seq")?;
        let entry_a = fields
            .opt_value("entry_a")?
            .map(DivergingEntryInfo::from_value)
            .transpose()?;
        let entry_b = fields
            .opt_value("entry_b")?
            .map(DivergingEntryInfo::from_value)
            .transpose()?;
        let payloads_identical = fields.req_bool("payloads_identical")?;
        fields.finish()?;
        let diff = Self {
            seq,
            entry_a,
            entry_b,
            payloads_identical,
        };
        diff.validate()?;
        Ok(diff)
    }
}

impl BranchEntryDigest {
    pub(crate) fn to_value(&self) -> Result<Value, ReconcileError> {
        self.validate()?;
        Ok(cbor_map(vec![
            ("seq", Value::UInt(self.seq)),
            (
                "entry_id",
                Value::Bytes(self.entry_id.content_id().digest().to_vec()),
            ),
            ("signer_key", Value::Bytes(self.signer_key.to_vec())),
            ("payload_digest", Value::Bytes(self.payload_digest.to_vec())),
        ]))
    }

    pub(crate) fn from_value(value: Value) -> Result<Self, ReconcileError> {
        let mut fields = CborFields::from_value(value, BRANCH_ENTRY_DIGEST_KEYS)?;
        let seq = fields.req_u64("seq")?;
        let entry_id = envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("entry_id")?);
        let signer_key = fields.req_bytes::<32>("signer_key")?;
        let payload_digest = fields.req_bytes::<DIGEST_BYTES>("payload_digest")?;
        fields.finish()?;
        let entry = Self {
            seq,
            entry_id,
            signer_key,
            payload_digest,
        };
        entry.validate()?;
        Ok(entry)
    }
}

impl BranchSummary {
    pub(crate) fn to_value(&self) -> Result<Value, ReconcileError> {
        let mut encoded_entries = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            encoded_entries.push(entry.to_value()?);
        }
        Ok(cbor_map(vec![
            ("selector", Value::Text(self.selector.as_str().to_owned())),
            ("head_seq", Value::UInt(self.head_seq)),
            (
                "head_entry_id",
                Value::Bytes(self.head_entry_id.content_id().digest().to_vec()),
            ),
            ("entry_count", Value::UInt(self.entry_count)),
            ("branch_digest", Value::Bytes(self.branch_digest.to_vec())),
            ("entries", Value::Array(encoded_entries)),
        ]))
    }

    pub(crate) fn from_value(value: Value) -> Result<Self, ReconcileError> {
        let mut fields = CborFields::from_value(value, BRANCH_SUMMARY_KEYS)?;
        let selector = ForkBranchSelector::parse(&fields.req_text("selector")?)?;
        let head_seq = fields.req_u64("head_seq")?;
        let head_entry_id =
            envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("head_entry_id")?);
        let entry_count = fields.req_u64("entry_count")?;
        let branch_digest = fields.req_bytes::<DIGEST_BYTES>("branch_digest")?;
        let raw_entries = fields.req_array("entries")?;
        fields.finish()?;
        let mut entries = Vec::with_capacity(raw_entries.len());
        for item in raw_entries {
            entries.push(BranchEntryDigest::from_value(item)?);
        }
        Ok(Self {
            selector,
            head_seq,
            head_entry_id,
            entry_count,
            branch_digest,
            entries,
        })
    }
}

impl AffectedGraphSummary {
    pub(crate) fn to_value(&self) -> Result<Value, ReconcileError> {
        self.validate()?;
        Ok(cbor_map(vec![
            (
                "total_diverging_entries",
                Value::UInt(self.total_diverging_entries),
            ),
            (
                "branch_a_entry_count",
                Value::UInt(self.branch_a_entry_count),
            ),
            (
                "branch_b_entry_count",
                Value::UInt(self.branch_b_entry_count),
            ),
            (
                "distinct_payload_digests",
                Value::UInt(self.distinct_payload_digests),
            ),
            (
                "affected_blob_refs",
                Value::Array(
                    self.affected_blob_refs
                        .iter()
                        .map(|id| Value::Bytes(id.content_id().digest().to_vec()))
                        .collect(),
                ),
            ),
            (
                "affected_graphs",
                Value::Array(
                    self.affected_graphs
                        .iter()
                        .map(|id| Value::Bytes(id.as_bytes().to_vec()))
                        .collect(),
                ),
            ),
            (
                "affected_signers",
                Value::Array(
                    self.affected_signers
                        .iter()
                        .map(|k| Value::Bytes(k.to_vec()))
                        .collect(),
                ),
            ),
        ]))
    }

    pub(crate) fn from_value(value: Value) -> Result<Self, ReconcileError> {
        let mut fields = CborFields::from_value(value, AFFECTED_SUMMARY_KEYS)?;
        let total_diverging_entries = fields.req_u64("total_diverging_entries")?;
        let first_branch_count = fields.req_u64("branch_a_entry_count")?;
        let second_branch_count = fields.req_u64("branch_b_entry_count")?;
        let distinct_payload_digests = fields.req_u64("distinct_payload_digests")?;
        let affected_blob_refs = decode_sorted_envelope_vec(
            fields.req_array("affected_blob_refs")?,
            "affected_summary.affected_blob_refs",
        )?;
        let affected_graphs = decode_sorted_graph_vec(
            fields.req_array("affected_graphs")?,
            "affected_summary.affected_graphs",
        )?;
        let affected_signers = decode_sorted_key_set(
            fields.req_array("affected_signers")?,
            "affected_summary.affected_signers",
        )?;
        fields.finish()?;
        let summary = Self {
            total_diverging_entries,
            branch_a_entry_count: first_branch_count,
            branch_b_entry_count: second_branch_count,
            distinct_payload_digests,
            affected_blob_refs,
            affected_graphs,
            affected_signers,
        };
        summary.validate()?;
        Ok(summary)
    }
}

pub(crate) fn encode_fork_report_cbor(
    report: &ForkInspectionReport,
) -> Result<Vec<u8>, ReconcileError> {
    report.validate()?;
    let mut encoded_diffs = Vec::with_capacity(report.diverging_diffs.len());
    for diff in &report.diverging_diffs {
        encoded_diffs.push(diff.to_value()?);
    }
    encode_cbor_map(vec![
        ("v", Value::UInt(report.v)),
        (
            "journal_id",
            Value::Bytes(report.journal_id.content_id().digest().to_vec()),
        ),
        ("mode", Value::Text(mode_as_str(report.mode).to_owned())),
        ("fork_proof", fork_proof_to_cbor(&report.fork_proof)?),
        (
            "fork_proof_digest",
            Value::Bytes(report.fork_proof_digest.to_vec()),
        ),
        (
            "equivocating_writer_key",
            Value::Bytes(report.equivocating_writer_key.to_vec()),
        ),
        (
            "common_ancestor_seq",
            Value::UInt(report.common_ancestor_seq),
        ),
        (
            "common_ancestor_id",
            Value::Bytes(report.common_ancestor_id.content_id().digest().to_vec()),
        ),
        ("branch_a", report.branch_a.to_value()?),
        ("branch_b", report.branch_b.to_value()?),
        ("diverging_diffs", Value::Array(encoded_diffs)),
        ("affected_summary", report.affected_summary.to_value()?),
    ])
}

pub(crate) fn decode_fork_report_cbor(
    bytes: &[u8],
) -> Result<ForkInspectionReport, ReconcileError> {
    let mut fields = CborFields::decode_closed(bytes, FORK_REPORT_KEYS)?;
    let v = fields.req_u64("v")?;
    if v != JOURNAL_RECONCILE_WIRE_VERSION {
        return Err(ReconcileError::UnsupportedVersion { found: v });
    }
    let journal_id = envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("journal_id")?);
    let mode = mode_from_str(&fields.req_text("mode")?)?;
    let fork_proof = fork_proof_from_cbor(fields.req_value("fork_proof")?)?;
    let proof_digest = fields.req_bytes::<DIGEST_BYTES>("fork_proof_digest")?;
    let equivocating_writer_key = fields.req_bytes::<32>("equivocating_writer_key")?;
    let common_ancestor_seq = fields.req_u64("common_ancestor_seq")?;
    let common_ancestor_id =
        envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("common_ancestor_id")?);
    let branch_a = BranchSummary::from_value(fields.req_value("branch_a")?)?;
    let branch_b = BranchSummary::from_value(fields.req_value("branch_b")?)?;
    let raw_diffs = fields.req_array("diverging_diffs")?;
    let affected_summary = AffectedGraphSummary::from_value(fields.req_value("affected_summary")?)?;
    fields.finish()?;

    let mut diverging_diffs = Vec::with_capacity(raw_diffs.len());
    for item in raw_diffs {
        diverging_diffs.push(SideBySideEntryDiff::from_value(item)?);
    }
    let report = ForkInspectionReport {
        v,
        journal_id,
        mode,
        fork_proof,
        fork_proof_digest: proof_digest,
        equivocating_writer_key,
        common_ancestor_seq,
        common_ancestor_id,
        branch_a,
        branch_b,
        diverging_diffs,
        affected_summary,
    };
    report.validate()?;
    Ok(report)
}
