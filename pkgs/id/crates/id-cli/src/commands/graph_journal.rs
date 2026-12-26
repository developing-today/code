//! Operator CLI commands for `id.journal/v1` witness-set handover checkpoints,
//! verifiable prefix pruning, retention pins, fork inspection, and signed fork
//! reconciliation (`IDEA-0655`, `IDEA-0656`).
//!
//! All mutating operations take explicit canonical CBOR record files and
//! caller-supplied monotonic clock ticks (zero wall-clock reads), while all
//! plain-text TSV output escapes untrusted fields via [`super::text::plain_field`].

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use clap::Subcommand;
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalId, JournalStatus, OpenedJournalEntry, VerificationMode,
    open_entry,
};
use id_core::graph::journal_handover::{PrefixPruneTombstone, WitnessHandoverCheckpoint};
use id_core::graph::journal_reconcile::{ForkResolutionPolicy, JournalForkResolution};
use id_core::hash_profile::ProfileDispatch;
use id_core::hex::hex_encode;
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{Envelope, EnvelopeId};
use id_store::graph_journal_maintenance::{
    HandoverOutcome, JournalPinReason, JournalRetentionPin, PruneOutcome, ReconcileOutcome,
};
use id_store::graph_journal_store::GraphJournalStore;
use serde::Serialize;

use super::text::plain_field;

/// Operator maintenance subcommands for a persistent [`GraphJournalStore`].
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum GraphJournalAction {
    /// Show journal replay status, active witness epoch, prune tombstone,
    /// retention pins, writer fences, resolutions, and archived fork entries.
    Status {
        /// Path to the persistent `redb` `GraphJournalStore` file.
        #[arg(long)]
        store_path: PathBuf,
        /// 64-hex-character `raw-blake3-256` journal genesis ID.
        #[arg(long)]
        journal_id: String,
        /// Trust policy (`full` or `quorum`).
        #[arg(long, default_value = "quorum")]
        trust: String,
        /// Emit machine-readable JSON instead of TSV.
        #[arg(long)]
        json: bool,
    },
    /// Verify and apply a signed [`WitnessHandoverCheckpoint`] from a canonical CBOR file.
    HandoverApply {
        /// Path to the persistent `redb` `GraphJournalStore` file.
        #[arg(long)]
        store_path: PathBuf,
        /// Path to canonical CBOR file encoding a `WitnessHandoverCheckpoint`.
        #[arg(long)]
        handover_cbor: PathBuf,
        /// Emit machine-readable JSON instead of TSV.
        #[arg(long)]
        json: bool,
    },
    /// Verify and apply a signed [`PrefixPruneTombstone`] from a canonical CBOR file.
    PrunePrefix {
        /// Path to the persistent `redb` `GraphJournalStore` file.
        #[arg(long)]
        store_path: PathBuf,
        /// Path to canonical CBOR file encoding a `PrefixPruneTombstone`.
        #[arg(long)]
        tombstone_cbor: PathBuf,
        /// Explicit caller-supplied monotonic clock tick in milliseconds.
        #[arg(long)]
        now_mono_ms: u64,
        /// Emit machine-readable JSON instead of TSV.
        #[arg(long)]
        json: bool,
    },
    /// Add or tighten a monotonic retention pin protecting a journal prefix from pruning.
    PinAdd {
        /// Path to the persistent `redb` `GraphJournalStore` file.
        #[arg(long)]
        store_path: PathBuf,
        /// 64-hex-character `raw-blake3-256` journal genesis ID.
        #[arg(long)]
        journal_id: String,
        /// Unique retention pin identifier (`1..=128` bytes).
        #[arg(long)]
        pin_id: String,
        /// Lowest sequence number that must remain unpruned (`>= 1`).
        #[arg(long)]
        retain_from_seq: u64,
        /// Hold reason (`replica_cursor`, `rollback_window`, `audit_hold`, `gc_barrier`, `operator_hold`).
        #[arg(long, default_value = "operator_hold")]
        reason: String,
        /// Monotonic clock tick when this pin is created.
        #[arg(long)]
        created_mono_ms: u64,
        /// Optional monotonic expiry tick (omit for indefinite hold).
        #[arg(long)]
        expires_at_mono_ms: Option<u64>,
        /// Emit machine-readable JSON instead of TSV.
        #[arg(long)]
        json: bool,
    },
    /// Remove a retention pin by `(journal_id, pin_id)`.
    PinRemove {
        /// Path to the persistent `redb` `GraphJournalStore` file.
        #[arg(long)]
        store_path: PathBuf,
        /// 64-hex-character `raw-blake3-256` journal genesis ID.
        #[arg(long)]
        journal_id: String,
        /// Retention pin identifier to remove.
        #[arg(long)]
        pin_id: String,
        /// Emit machine-readable JSON instead of TSV.
        #[arg(long)]
        json: bool,
    },
    /// List all persisted retention pins for a journal.
    PinList {
        /// Path to the persistent `redb` `GraphJournalStore` file.
        #[arg(long)]
        store_path: PathBuf,
        /// 64-hex-character `raw-blake3-256` journal genesis ID.
        #[arg(long)]
        journal_id: String,
        /// Emit machine-readable JSON instead of TSV.
        #[arg(long)]
        json: bool,
    },
    /// Inspect an active fork in read-only mode, displaying side-by-side branch
    /// digests, affected summary, and local high-water compatibility.
    InspectFork {
        /// Path to the persistent `redb` `GraphJournalStore` file.
        #[arg(long)]
        store_path: PathBuf,
        /// 64-hex-character `raw-blake3-256` journal genesis ID.
        #[arg(long)]
        journal_id: String,
        /// Emit machine-readable JSON instead of TSV.
        #[arg(long)]
        json: bool,
    },
    /// Apply a signed [`JournalForkResolution`] from a canonical CBOR file,
    /// fencing the equivocating writer and archiving the losing branch atomically.
    ReconcileFork {
        /// Path to the persistent `redb` `GraphJournalStore` file.
        #[arg(long)]
        store_path: PathBuf,
        /// Path to canonical CBOR file encoding a `JournalForkResolution`.
        #[arg(long)]
        resolution_cbor: PathBuf,
        /// Required approver quorum threshold (`>= 1`).
        #[arg(long, default_value_t = 1)]
        quorum_m: u16,
        /// Authorized approver Ed25519 verifying keys (64 hex chars each).
        #[arg(long = "operator-key", required = true)]
        operator_keys: Vec<String>,
        /// Optional canonical signed envelope CBOR files for reintegration entries.
        #[arg(long = "reintegration-entry")]
        reintegration_entry_files: Vec<PathBuf>,
        /// Emit machine-readable JSON instead of TSV.
        #[arg(long)]
        json: bool,
    },
    /// Verify full journal replay and cryptographic integrity of all 6 maintenance tables.
    VerifyIntegrity {
        /// Path to the persistent `redb` `GraphJournalStore` file.
        #[arg(long)]
        store_path: PathBuf,
        /// 64-hex-character `raw-blake3-256` journal genesis ID.
        #[arg(long)]
        journal_id: String,
        /// Trust policy (`full` or `quorum`).
        #[arg(long, default_value = "quorum")]
        trust: String,
        /// Emit machine-readable JSON instead of TSV.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Serialize)]
struct StatusReportJson {
    journal_id: String,
    status: String,
    head_seq: Option<u64>,
    fork_seq: Option<u64>,
    verified_mode: Option<String>,
    active_witness_epoch: u64,
    witness_quorum_m: u16,
    witness_count: usize,
    handover_count: usize,
    pruned_through_seq: Option<u64>,
    retention_pin_count: usize,
    fenced_writers: Vec<String>,
    resolution_count: usize,
    archived_fork_entry_count: usize,
}

#[derive(Debug, Serialize)]
struct HandoverResultJson {
    outcome: String,
    handover_id: String,
    active_epoch: u64,
}

#[derive(Debug, Serialize)]
struct PruneResultJson {
    outcome: String,
    tombstone_id: String,
    pruned_through_seq: u64,
    retained_from_seq: u64,
    witness_epoch: u64,
    entries_deleted: u64,
    index_rows_deleted: u64,
    pruned_blob_refs: Vec<String>,
}

#[derive(Debug, Serialize)]
struct PinJson {
    journal_id: String,
    pin_id: String,
    retain_from_seq: u64,
    reason: String,
    created_mono_ms: u64,
    expires_at_mono_ms: Option<u64>,
}

#[derive(Debug, Serialize)]
struct PinRemoveJson {
    journal_id: String,
    pin_id: String,
    removed: bool,
}

#[derive(Debug, Serialize)]
struct ForkInspectJson {
    journal_id: String,
    fork_proof_digest: String,
    equivocating_writer_key: String,
    fork_seq: u64,
    common_ancestor_seq: u64,
    common_ancestor_id: String,
    common_ancestor_chain_acc: String,
    branch_a_head_seq: u64,
    branch_a_head_id: String,
    branch_a_entry_count: u64,
    branch_a_digest: String,
    branch_a_compatible_with_hw: bool,
    branch_b_head_seq: u64,
    branch_b_head_id: String,
    branch_b_entry_count: u64,
    branch_b_digest: String,
    branch_b_compatible_with_hw: bool,
    total_diverging_entries: u64,
    affected_blob_count: usize,
    active_writer_epoch: u64,
}

#[derive(Debug, Serialize)]
struct ReconcileResultJson {
    outcome: String,
    resolution_id: String,
    fork_proof_digest: String,
    surviving_branch: String,
    winning_head_seq: u64,
    winning_head_id: String,
    fenced_signer: String,
    successor_epoch: u64,
    archived_count: usize,
    reintegration_count: usize,
}

#[derive(Debug, Serialize)]
struct VerifyIntegrityJson {
    journal_id: String,
    integrity_ok: bool,
    status: String,
    head_seq: Option<u64>,
    fork_seq: Option<u64>,
    applied_entries: usize,
}

fn parse_hex_32(input: &str, field: &str) -> Result<[u8; DIGEST_BYTES]> {
    let trimmed = input.trim();
    if trimmed.len() != DIGEST_BYTES * 2 {
        bail!(
            "{field} must be exactly 64 hex characters, got {}",
            trimmed.len()
        );
    }
    let bytes = trimmed.as_bytes();
    let mut out = [0u8; DIGEST_BYTES];
    for (idx, slot) in out.iter_mut().enumerate() {
        let hi = decode_hex_nibble(bytes[idx * 2], field)?;
        let lo = decode_hex_nibble(bytes[idx * 2 + 1], field)?;
        *slot = (hi << 4) | lo;
    }
    Ok(out)
}

fn decode_hex_nibble(byte: u8, field: &str) -> Result<u8> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => bail!("{field} contains non-hex byte 0x{byte:02x}"),
    }
}

pub(crate) fn parse_journal_id(hex: &str) -> Result<JournalId> {
    let digest = parse_hex_32(hex, "journal_id")?;
    Ok(EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        digest,
    )))
}

fn parse_trust_policy(value: &str) -> Result<CheckpointTrustPolicy> {
    match value {
        "full" => Ok(CheckpointTrustPolicy::FullChainOnly),
        "quorum" => Ok(CheckpointTrustPolicy::TrustedQuorum),
        other => bail!("unknown trust policy `{other}` (expected `full` or `quorum`)"),
    }
}

fn env_hex(id: &EnvelopeId) -> String {
    hex_encode(id.content_id().digest())
}

fn format_mode(mode: VerificationMode) -> String {
    match mode {
        VerificationMode::FullChainVerified => "full_chain".to_owned(),
        VerificationMode::CheckpointTrusted { checkpoint_seq, .. } => {
            format!("checkpoint_trusted:{checkpoint_seq}")
        }
    }
}

/// Execute a [`GraphJournalAction`] and print the rendered output to stdout.
pub fn cmd_graph_journal(action: &GraphJournalAction) -> Result<()> {
    let rendered = run_graph_journal(action)?;
    print!("{rendered}");
    Ok(())
}

/// Execute a [`GraphJournalAction`] and return the deterministic JSON or
/// `plain_field`-sanitized TSV output string.
pub fn run_graph_journal(action: &GraphJournalAction) -> Result<String> {
    match action {
        GraphJournalAction::Status {
            store_path,
            journal_id,
            trust,
            json,
        } => run_status(store_path, journal_id, trust, *json),
        GraphJournalAction::HandoverApply {
            store_path,
            handover_cbor,
            json,
        } => run_handover_apply(store_path, handover_cbor, *json),
        GraphJournalAction::PrunePrefix {
            store_path,
            tombstone_cbor,
            now_mono_ms,
            json,
        } => run_prune_prefix(store_path, tombstone_cbor, *now_mono_ms, *json),
        GraphJournalAction::PinAdd {
            store_path,
            journal_id,
            pin_id,
            retain_from_seq,
            reason,
            created_mono_ms,
            expires_at_mono_ms,
            json,
        } => run_pin_add(
            store_path,
            journal_id,
            pin_id,
            *retain_from_seq,
            reason,
            *created_mono_ms,
            *expires_at_mono_ms,
            *json,
        ),
        GraphJournalAction::PinRemove {
            store_path,
            journal_id,
            pin_id,
            json,
        } => run_pin_remove(store_path, journal_id, pin_id, *json),
        GraphJournalAction::PinList {
            store_path,
            journal_id,
            json,
        } => run_pin_list(store_path, journal_id, *json),
        GraphJournalAction::InspectFork {
            store_path,
            journal_id,
            json,
        } => run_inspect_fork(store_path, journal_id, *json),
        GraphJournalAction::ReconcileFork {
            store_path,
            resolution_cbor,
            quorum_m,
            operator_keys,
            reintegration_entry_files,
            json,
        } => run_reconcile_fork(
            store_path,
            resolution_cbor,
            *quorum_m,
            operator_keys,
            reintegration_entry_files,
            *json,
        ),
        GraphJournalAction::VerifyIntegrity {
            store_path,
            journal_id,
            trust,
            json,
        } => run_verify_integrity(store_path, journal_id, trust, *json),
    }
}

fn run_status(
    store_path: &PathBuf,
    journal_id_hex: &str,
    trust: &str,
    json: bool,
) -> Result<String> {
    let jid = parse_journal_id(journal_id_hex)?;
    let policy = parse_trust_policy(trust)?;
    let store = GraphJournalStore::open(store_path).context("open GraphJournalStore")?;
    let replay = store.open_journal(&jid, None, policy)?;
    let maint = store.maintenance();
    let (active_witness_epoch, active_policy) = maint.active_checkpoint_policy(&jid)?;
    let handovers = maint.list_handovers(&jid)?;
    let tombstone = maint.get_prune_tombstone(&jid)?;
    let pins = maint.list_retention_pins(&jid)?;
    let fences = maint.list_writer_fences(&jid)?;
    let resolutions = maint.list_fork_resolutions(&jid)?;
    let archived = maint.list_archived_fork_entries(&jid)?;

    let (status_label, head_seq, fork_seq, verified_mode) = match replay.status {
        JournalStatus::Empty => ("empty".to_owned(), None, None, None),
        JournalStatus::Clean {
            head_seq,
            verified_mode,
            ..
        } => (
            "clean".to_owned(),
            Some(head_seq),
            None,
            Some(format_mode(verified_mode)),
        ),
        JournalStatus::Forked { fork_seq, .. } => ("forked".to_owned(), None, Some(fork_seq), None),
    };

    let report = StatusReportJson {
        journal_id: env_hex(&jid),
        status: status_label,
        head_seq,
        fork_seq,
        verified_mode,
        active_witness_epoch,
        witness_quorum_m: active_policy.quorum_m,
        witness_count: active_policy.witness_keys.len(),
        handover_count: handovers.len(),
        pruned_through_seq: tombstone.map(|(_, r)| r.pruned_through_seq),
        retention_pin_count: pins.len(),
        fenced_writers: fences
            .iter()
            .map(|f| hex_encode(&f.fenced_writer_key))
            .collect(),
        resolution_count: resolutions.len(),
        archived_fork_entry_count: archived.len(),
    };

    if json {
        return Ok(format!("{}\n", serde_json::to_string_pretty(&report)?));
    }
    let mut out = String::new();
    let _ = writeln!(out, "journal_id\t{}", plain_field(&report.journal_id));
    let _ = writeln!(out, "status\t{}", plain_field(&report.status));
    if let Some(h) = report.head_seq {
        let _ = writeln!(out, "head_seq\t{h}");
    }
    if let Some(f) = report.fork_seq {
        let _ = writeln!(out, "fork_seq\t{f}");
    }
    let _ = writeln!(out, "active_witness_epoch\t{}", report.active_witness_epoch);
    let _ = writeln!(
        out,
        "witness_quorum\t{}/{}",
        report.witness_quorum_m, report.witness_count
    );
    let _ = writeln!(out, "handover_count\t{}", report.handover_count);
    let _ = writeln!(
        out,
        "pruned_through_seq\t{}",
        report
            .pruned_through_seq
            .map_or_else(|| "none".to_owned(), |s| s.to_string())
    );
    let _ = writeln!(out, "retention_pins\t{}", report.retention_pin_count);
    let _ = writeln!(out, "fenced_writers\t{}", report.fenced_writers.len());
    let _ = writeln!(out, "resolutions\t{}", report.resolution_count);
    let _ = writeln!(
        out,
        "archived_fork_entries\t{}",
        report.archived_fork_entry_count
    );
    Ok(out)
}

fn run_handover_apply(store_path: &PathBuf, handover_cbor: &PathBuf, json: bool) -> Result<String> {
    let bytes = fs::read(handover_cbor)
        .with_context(|| format!("read handover CBOR {}", handover_cbor.display()))?;
    let handover = WitnessHandoverCheckpoint::decode_canonical(&bytes)
        .context("decode canonical WitnessHandoverCheckpoint")?;
    let store = GraphJournalStore::open(store_path).context("open GraphJournalStore")?;
    let outcome = store.maintenance().apply_witness_handover(&handover)?;
    let (label, handover_id, active_epoch) = match outcome {
        HandoverOutcome::Applied {
            handover_id,
            active_epoch,
        } => ("applied", handover_id.to_hex(), active_epoch),
        HandoverOutcome::AlreadyApplied {
            handover_id,
            active_epoch,
        } => ("already_applied", handover_id.to_hex(), active_epoch),
    };
    let report = HandoverResultJson {
        outcome: label.to_owned(),
        handover_id,
        active_epoch,
    };
    if json {
        return Ok(format!("{}\n", serde_json::to_string_pretty(&report)?));
    }
    Ok(format!(
        "{}\t{}\t{}\n",
        plain_field(&report.outcome),
        plain_field(&report.handover_id),
        report.active_epoch
    ))
}

fn run_prune_prefix(
    store_path: &PathBuf,
    tombstone_cbor: &PathBuf,
    now_mono_ms: u64,
    json: bool,
) -> Result<String> {
    let bytes = fs::read(tombstone_cbor)
        .with_context(|| format!("read tombstone CBOR {}", tombstone_cbor.display()))?;
    let tombstone = PrefixPruneTombstone::decode_canonical(&bytes)
        .context("decode canonical PrefixPruneTombstone")?;
    let store = GraphJournalStore::open(store_path).context("open GraphJournalStore")?;
    let outcome = store
        .maintenance()
        .prune_prefix_before_checkpoint(&tombstone, now_mono_ms)?;
    let (label, rep) = match outcome {
        PruneOutcome::Pruned(r) => ("pruned", r),
        PruneOutcome::AlreadyPruned(r) => ("already_pruned", r),
    };
    let report = PruneResultJson {
        outcome: label.to_owned(),
        tombstone_id: rep.tombstone_id.to_hex(),
        pruned_through_seq: rep.pruned_through_seq,
        retained_from_seq: rep.retained_from_seq,
        witness_epoch: rep.witness_epoch,
        entries_deleted: rep.entries_deleted,
        index_rows_deleted: rep.index_rows_deleted,
        pruned_blob_refs: rep.pruned_blob_refs.iter().map(env_hex).collect(),
    };
    if json {
        return Ok(format!("{}\n", serde_json::to_string_pretty(&report)?));
    }
    Ok(format!(
        "{}\t{}\t{}\t{}\t{}\n",
        plain_field(&report.outcome),
        plain_field(&report.tombstone_id),
        report.pruned_through_seq,
        report.entries_deleted,
        report.index_rows_deleted
    ))
}

fn run_pin_add(
    store_path: &PathBuf,
    journal_id_hex: &str,
    pin_id: &str,
    retain_from_seq: u64,
    reason: &str,
    created_mono_ms: u64,
    expires_at_mono_ms: Option<u64>,
    json: bool,
) -> Result<String> {
    let jid = parse_journal_id(journal_id_hex)?;
    let parsed_reason = JournalPinReason::parse(reason)?;
    let store = GraphJournalStore::open(store_path).context("open GraphJournalStore")?;
    let effective = store.maintenance().pin_retention(JournalRetentionPin {
        journal_id: jid,
        pin_id: pin_id.to_owned(),
        retain_from_seq,
        reason: parsed_reason,
        created_mono_ms,
        expires_at_mono_ms,
    })?;
    let item = PinJson {
        journal_id: env_hex(&effective.journal_id),
        pin_id: effective.pin_id,
        retain_from_seq: effective.retain_from_seq,
        reason: effective.reason.as_str().to_owned(),
        created_mono_ms: effective.created_mono_ms,
        expires_at_mono_ms: effective.expires_at_mono_ms,
    };
    if json {
        return Ok(format!("{}\n", serde_json::to_string_pretty(&item)?));
    }
    Ok(format!(
        "{}\t{}\t{}\t{}\n",
        plain_field(&item.pin_id),
        item.retain_from_seq,
        plain_field(&item.reason),
        item.expires_at_mono_ms
            .map_or_else(|| "indefinite".to_owned(), |e| e.to_string())
    ))
}

fn run_pin_remove(
    store_path: &PathBuf,
    journal_id_hex: &str,
    pin_id: &str,
    json: bool,
) -> Result<String> {
    let jid = parse_journal_id(journal_id_hex)?;
    let store = GraphJournalStore::open(store_path).context("open GraphJournalStore")?;
    let removed = store.maintenance().unpin_retention(&jid, pin_id)?;
    let item = PinRemoveJson {
        journal_id: env_hex(&jid),
        pin_id: pin_id.to_owned(),
        removed,
    };
    if json {
        return Ok(format!("{}\n", serde_json::to_string_pretty(&item)?));
    }
    Ok(format!("{}\t{}\n", plain_field(&item.pin_id), item.removed))
}

fn run_pin_list(store_path: &PathBuf, journal_id_hex: &str, json: bool) -> Result<String> {
    let jid = parse_journal_id(journal_id_hex)?;
    let store = GraphJournalStore::open(store_path).context("open GraphJournalStore")?;
    let pins = store.maintenance().list_retention_pins(&jid)?;
    let items: Vec<PinJson> = pins
        .into_iter()
        .map(|p| PinJson {
            journal_id: env_hex(&p.journal_id),
            pin_id: p.pin_id,
            retain_from_seq: p.retain_from_seq,
            reason: p.reason.as_str().to_owned(),
            created_mono_ms: p.created_mono_ms,
            expires_at_mono_ms: p.expires_at_mono_ms,
        })
        .collect();
    if json {
        return Ok(format!("{}\n", serde_json::to_string_pretty(&items)?));
    }
    let mut out = String::new();
    for item in &items {
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}",
            plain_field(&item.pin_id),
            item.retain_from_seq,
            plain_field(&item.reason),
            item.expires_at_mono_ms
                .map_or_else(|| "indefinite".to_owned(), |e| e.to_string())
        );
    }
    Ok(out)
}

fn run_inspect_fork(store_path: &PathBuf, journal_id_hex: &str, json: bool) -> Result<String> {
    let jid = parse_journal_id(journal_id_hex)?;
    let store = GraphJournalStore::open(store_path).context("open GraphJournalStore")?;
    let insp = store.maintenance().inspect_fork(&jid)?;
    let r = &insp.report;
    let payload = ForkInspectJson {
        journal_id: env_hex(&r.journal_id),
        fork_proof_digest: hex_encode(&r.fork_proof_digest),
        equivocating_writer_key: hex_encode(&r.equivocating_writer_key),
        fork_seq: r.fork_proof.seq,
        common_ancestor_seq: r.common_ancestor_seq,
        common_ancestor_id: env_hex(&r.common_ancestor_id),
        common_ancestor_chain_acc: hex_encode(&insp.common_ancestor_chain_acc),
        branch_a_head_seq: r.branch_a.head_seq,
        branch_a_head_id: env_hex(&r.branch_a.head_entry_id),
        branch_a_entry_count: r.branch_a.entry_count,
        branch_a_digest: hex_encode(&r.branch_a.branch_digest),
        branch_a_compatible_with_hw: insp.branch_a_compatible_with_hw,
        branch_b_head_seq: r.branch_b.head_seq,
        branch_b_head_id: env_hex(&r.branch_b.head_entry_id),
        branch_b_entry_count: r.branch_b.entry_count,
        branch_b_digest: hex_encode(&r.branch_b.branch_digest),
        branch_b_compatible_with_hw: insp.branch_b_compatible_with_hw,
        total_diverging_entries: r.affected_summary.total_diverging_entries,
        affected_blob_count: r.affected_summary.affected_blob_refs.len(),
        active_writer_epoch: insp.active_writer_epoch,
    };
    if json {
        return Ok(format!("{}\n", serde_json::to_string_pretty(&payload)?));
    }
    let mut out = String::new();
    let _ = writeln!(out, "journal_id\t{}", plain_field(&payload.journal_id));
    let _ = writeln!(
        out,
        "fork_proof_digest\t{}",
        plain_field(&payload.fork_proof_digest)
    );
    let _ = writeln!(
        out,
        "equivocating_writer\t{}",
        plain_field(&payload.equivocating_writer_key)
    );
    let _ = writeln!(out, "fork_seq\t{}", payload.fork_seq);
    let _ = writeln!(
        out,
        "common_ancestor\t{}\t{}",
        payload.common_ancestor_seq,
        plain_field(&payload.common_ancestor_id)
    );
    let _ = writeln!(
        out,
        "branch_a\thead_seq={}\tcount={}\thw_compat={}\tdigest={}",
        payload.branch_a_head_seq,
        payload.branch_a_entry_count,
        payload.branch_a_compatible_with_hw,
        plain_field(&payload.branch_a_digest)
    );
    let _ = writeln!(
        out,
        "branch_b\thead_seq={}\tcount={}\thw_compat={}\tdigest={}",
        payload.branch_b_head_seq,
        payload.branch_b_entry_count,
        payload.branch_b_compatible_with_hw,
        plain_field(&payload.branch_b_digest)
    );
    Ok(out)
}

fn run_reconcile_fork(
    store_path: &PathBuf,
    resolution_cbor: &PathBuf,
    quorum_m: u16,
    operator_keys: &[String],
    reintegration_entry_files: &[PathBuf],
    json: bool,
) -> Result<String> {
    let bytes = fs::read(resolution_cbor)
        .with_context(|| format!("read resolution CBOR {}", resolution_cbor.display()))?;
    let resolution = JournalForkResolution::decode_canonical(&bytes)
        .context("decode canonical JournalForkResolution")?;
    let mut keys = BTreeSet::new();
    for key_hex in operator_keys {
        keys.insert(parse_hex_32(key_hex, "operator_key")?);
    }
    let policy = ForkResolutionPolicy::operator_quorum(quorum_m, keys)?;

    let dispatch = ProfileDispatch::default();
    let mut reint_entries: Vec<OpenedJournalEntry> =
        Vec::with_capacity(reintegration_entry_files.len());
    for path in reintegration_entry_files {
        let raw = fs::read(path)
            .with_context(|| format!("read reintegration entry {}", path.display()))?;
        let env = Envelope::decode(&raw)?;
        reint_entries.push(open_entry(env, &dispatch)?);
    }

    let store = GraphJournalStore::open(store_path).context("open GraphJournalStore")?;
    let outcome = store
        .maintenance()
        .reconcile_fork(&resolution, &policy, &reint_entries)?;
    let (label, rec) = match outcome {
        ReconcileOutcome::Reconciled(r) => ("reconciled", r),
        ReconcileOutcome::AlreadyReconciled(r) => ("already_reconciled", r),
    };
    let report = ReconcileResultJson {
        outcome: label.to_owned(),
        resolution_id: rec.resolution_id.to_hex(),
        fork_proof_digest: hex_encode(&rec.fork_proof_digest),
        surviving_branch: rec.surviving_branch.as_str().to_owned(),
        winning_head_seq: rec.winning_head_seq,
        winning_head_id: env_hex(&rec.winning_head_id),
        fenced_signer: hex_encode(&rec.fenced_signer),
        successor_epoch: rec.successor_epoch,
        archived_count: rec.archived_entry_ids.len(),
        reintegration_count: rec.reintegration_entry_ids.len(),
    };
    if json {
        return Ok(format!("{}\n", serde_json::to_string_pretty(&report)?));
    }
    Ok(format!(
        "{}\t{}\t{}\t{}\t{}\n",
        plain_field(&report.outcome),
        plain_field(&report.resolution_id),
        plain_field(&report.surviving_branch),
        report.winning_head_seq,
        report.successor_epoch
    ))
}

fn run_verify_integrity(
    store_path: &PathBuf,
    journal_id_hex: &str,
    trust: &str,
    json: bool,
) -> Result<String> {
    let jid = parse_journal_id(journal_id_hex)?;
    let policy = parse_trust_policy(trust)?;
    let store = GraphJournalStore::open(store_path).context("open GraphJournalStore")?;
    let replay = store.verify_integrity(&jid, policy)?;
    let (status_label, head_seq, fork_seq) = match replay.status {
        JournalStatus::Empty => ("empty", None, None),
        JournalStatus::Clean { head_seq, .. } => ("clean", Some(head_seq), None),
        JournalStatus::Forked { fork_seq, .. } => ("forked", None, Some(fork_seq)),
    };
    let report = VerifyIntegrityJson {
        journal_id: env_hex(&jid),
        integrity_ok: true,
        status: status_label.to_owned(),
        head_seq,
        fork_seq,
        applied_entries: replay.applied_entries.len(),
    };
    if json {
        return Ok(format!("{}\n", serde_json::to_string_pretty(&report)?));
    }
    Ok(format!(
        "ok\t{}\t{}\t{}\n",
        plain_field(&report.journal_id),
        plain_field(&report.status),
        report
            .head_seq
            .or(report.fork_seq)
            .map_or_else(|| "0".to_owned(), |s| s.to_string())
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use id_core::canonical_cbor::{Value, encode_canonical};
    use id_core::graph::journal::{
        JournalCheckpoint, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalMode,
        JournalPayload, JournalScope, WitnessAttestation, WriterSetSpec, advance_chain_acc,
        genesis_chain_acc,
    };
    use id_core::graph::journal_handover::{
        JOURNAL_HANDOVER_WIRE_VERSION, PrefixPrunePayload, WitnessHandoverPayload, policy_digest,
    };
    use id_core::graph::journal_reconcile::{
        ForkBranchSelector, JOURNAL_RECONCILE_WIRE_VERSION, JournalForkResolutionPayload,
        WriterKeyFence, build_archived_branch_receipt, journal_scope_digest,
    };
    use id_core::signed_envelope::LogicalGraphId;
    use tempfile::tempdir;

    fn key(seed: u8) -> SigningKey {
        let mut b = [0u8; 32];
        b[0] = seed.wrapping_mul(29).wrapping_add(5);
        b[31] = seed ^ 0x77;
        SigningKey::from_bytes(&b)
    }

    fn inline(s: &str) -> JournalPayload {
        JournalPayload::InlineCbor(encode_canonical(&Value::Text(s.to_owned())).unwrap())
    }

    #[test]
    fn cli_end_to_end_handover_pin_prune_inspect_reconcile_and_verify() {
        let dir = tempdir().unwrap();
        let store_path = dir.path().join("cli-journal.redb");
        let w1 = key(1);
        let w2 = key(2);
        let wit0 = key(10);
        let wit1 = key(11);
        let op = key(20);

        let p0 = JournalCheckpointPolicy {
            max_entries: 4,
            quorum_m: 1,
            witness_keys: BTreeSet::from([wit0.verifying_key().to_bytes()]),
        };
        let p1 = JournalCheckpointPolicy {
            max_entries: 4,
            quorum_m: 1,
            witness_keys: BTreeSet::from([wit1.verifying_key().to_bytes()]),
        };
        let genesis = JournalGenesis {
            scope: JournalScope::Session {
                session_id: "cli-test".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x33; 32]),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([w1.verifying_key().to_bytes()]),
            },
            checkpoint_policy: p0.clone(),
        }
        .sign(LogicalGraphId::new([1; 32]), "cli/gen", "w1", &w1)
        .unwrap();

        let store = GraphJournalStore::open(&store_path).unwrap();
        store.put_genesis(&genesis).unwrap();

        let mut entries = Vec::new();
        let mut accs = Vec::new();
        let mut prev = genesis.id;
        let mut acc = genesis_chain_acc(&genesis.id);
        for seq in 1..=4u64 {
            let e = JournalEntry {
                journal_id: genesis.id,
                seq,
                prev: vec![prev],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline(&format!("e{seq}")),
            }
            .sign(LogicalGraphId::new([1; 32]), "cli/e", "w1", &w1)
            .unwrap();
            store.ingest_entry(&e).unwrap();
            acc = advance_chain_acc(&acc, &e.id);
            prev = e.id;
            entries.push(e);
            accs.push(acc);
        }

        // Write handover 0 -> 1 CBOR file & apply via CLI.
        let handover = WitnessHandoverCheckpoint::sign(
            WitnessHandoverPayload {
                v: JOURNAL_HANDOVER_WIRE_VERSION,
                journal_id: genesis.id,
                from_epoch: 0,
                to_epoch: 1,
                prev_handover_id: None,
                anchor_seq: 2,
                anchor_entry_id: entries[1].id,
                anchor_chain_acc_hash: accs[1],
                anchor_checkpoint_id: None,
                prev_policy_digest: policy_digest(&p0).unwrap(),
                next_policy: p1.clone(),
                reason: "rotate to wit1".to_owned(),
            },
            &p0,
            &[&wit0],
            &[&wit1],
        )
        .unwrap();
        let handover_path = dir.path().join("handover.cbor");
        fs::write(&handover_path, handover.to_canonical_cbor().unwrap()).unwrap();

        // Ingest epoch-1 checkpoint at seq 2 for pruning.
        let mut cp2 = JournalCheckpoint {
            journal_id: genesis.id,
            checkpoint_seq: 2,
            entry_id: entries[1].id,
            prev_checkpoint_id: None,
            chain_acc_hash: accs[1],
            state_snapshot: None,
            witness_sigs: Vec::new(),
        };
        let digest = cp2.attestation_digest();
        cp2.witness_sigs
            .push(WitnessAttestation::sign(&wit1, &digest));
        let opened_cp2 = cp2
            .sign(LogicalGraphId::new([1; 32]), "cli/cp", "w1", &w1)
            .unwrap();
        store.ingest_checkpoint(&opened_cp2).unwrap();
        drop(store);

        let jid_hex = env_hex(&genesis.id);
        let h_out = run_graph_journal(&GraphJournalAction::HandoverApply {
            store_path: store_path.clone(),
            handover_cbor: handover_path,
            json: true,
        })
        .unwrap();
        assert!(h_out.contains("\"outcome\": \"applied\""));
        assert!(h_out.contains("\"active_epoch\": 1"));

        // Pin -> list -> verify TSV escaping -> remove.
        let _ = run_graph_journal(&GraphJournalAction::PinAdd {
            store_path: store_path.clone(),
            journal_id: jid_hex.clone(),
            pin_id: "hold-1".to_owned(),
            retain_from_seq: 1,
            reason: "audit_hold".to_owned(),
            created_mono_ms: 100,
            expires_at_mono_ms: None,
            json: false,
        })
        .unwrap();
        let list_out = run_graph_journal(&GraphJournalAction::PinList {
            store_path: store_path.clone(),
            journal_id: jid_hex.clone(),
            json: false,
        })
        .unwrap();
        assert!(list_out.contains("hold-1\t1\taudit_hold\tindefinite"));

        let tomb = PrefixPruneTombstone::sign(
            PrefixPrunePayload::from_checkpoint(&opened_cp2, 1, &p1, None, None, "prune 1..=2")
                .unwrap(),
            1,
            &p1,
            &[&wit1],
        )
        .unwrap();
        let tomb_path = dir.path().join("tomb.cbor");
        fs::write(&tomb_path, tomb.to_canonical_cbor().unwrap()).unwrap();

        // Pin blocks prune until removed.
        assert!(
            run_graph_journal(&GraphJournalAction::PrunePrefix {
                store_path: store_path.clone(),
                tombstone_cbor: tomb_path.clone(),
                now_mono_ms: 500,
                json: true,
            })
            .is_err()
        );
        let _ = run_graph_journal(&GraphJournalAction::PinRemove {
            store_path: store_path.clone(),
            journal_id: jid_hex.clone(),
            pin_id: "hold-1".to_owned(),
            json: false,
        })
        .unwrap();
        let prune_out = run_graph_journal(&GraphJournalAction::PrunePrefix {
            store_path: store_path.clone(),
            tombstone_cbor: tomb_path,
            now_mono_ms: 500,
            json: true,
        })
        .unwrap();
        assert!(prune_out.contains("\"pruned_through_seq\": 2"));

        // Induce fork at seq 5, inspect via CLI, reconcile via CLI, verify integrity!
        {
            let store = GraphJournalStore::open(&store_path).unwrap();
            let f_a = JournalEntry {
                journal_id: genesis.id,
                seq: 5,
                prev: vec![entries[3].id],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline("fork-a"),
            }
            .sign(LogicalGraphId::new([1; 32]), "cli/e", "w1", &w1)
            .unwrap();
            let f_b = JournalEntry {
                journal_id: genesis.id,
                seq: 5,
                prev: vec![entries[3].id],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline("fork-b"),
            }
            .sign(LogicalGraphId::new([1; 32]), "cli/e", "w1", &w1)
            .unwrap();
            store.ingest_entries_batch(&[f_a, f_b]).unwrap();
        }

        let verify_forked_out = run_graph_journal(&GraphJournalAction::VerifyIntegrity {
            store_path: store_path.clone(),
            journal_id: jid_hex.clone(),
            trust: "quorum".to_owned(),
            json: true,
        })
        .unwrap();
        let verify_forked_val: serde_json::Value =
            serde_json::from_str(&verify_forked_out).unwrap();
        assert_eq!(verify_forked_val["integrity_ok"], true);
        assert_eq!(verify_forked_val["status"], "forked");
        assert!(verify_forked_val["head_seq"].is_null());
        assert_eq!(verify_forked_val["fork_seq"], 5);

        let insp_json = run_graph_journal(&GraphJournalAction::InspectFork {
            store_path: store_path.clone(),
            journal_id: jid_hex.clone(),
            json: true,
        })
        .unwrap();
        assert!(insp_json.contains("\"fork_seq\": 5"));
        let insp_tsv = run_graph_journal(&GraphJournalAction::InspectFork {
            store_path: store_path.clone(),
            journal_id: jid_hex.clone(),
            json: false,
        })
        .unwrap();
        assert!(insp_tsv.contains("fork_seq\t5"));

        // Build signed resolution and apply via CLI.
        let insp = GraphJournalStore::open(&store_path)
            .unwrap()
            .maintenance()
            .inspect_fork(&genesis.id)
            .unwrap();
        let policy = ForkResolutionPolicy::operator_quorum(
            1,
            BTreeSet::from([op.verifying_key().to_bytes()]),
        )
        .unwrap();
        let receipt =
            build_archived_branch_receipt(&insp.report, ForkBranchSelector::BranchA, None).unwrap();
        let acc_a = advance_chain_acc(
            &insp.common_ancestor_chain_acc,
            &insp.report.branch_a.entries[0].entry_id,
        );
        let res = JournalForkResolution::sign(
            JournalForkResolutionPayload {
                v: JOURNAL_RECONCILE_WIRE_VERSION,
                resolution_nonce: [0x44; 16],
                journal_id: genesis.id,
                fork_proof_digest: insp.report.fork_proof_digest,
                common_ancestor_seq: insp.report.common_ancestor_seq,
                common_ancestor_id: insp.report.common_ancestor_id,
                surviving_branch: ForkBranchSelector::BranchA,
                surviving_head_seq: insp.report.branch_a.head_seq,
                surviving_head_id: insp.report.branch_a.head_entry_id,
                surviving_head_chain_acc_hash: acc_a,
                surviving_branch_digest: insp.report.branch_a.branch_digest,
                archived_branch_receipt: receipt,
                writer_fence: WriterKeyFence {
                    journal_id: genesis.id,
                    scope_digest: journal_scope_digest(&genesis.genesis.scope).unwrap(),
                    fenced_writer_key: w1.verifying_key().to_bytes(),
                    fenced_after_seq: insp.report.branch_a.head_seq,
                },
                replacement_writer_set: Some(WriterSetSpec {
                    epoch: 1,
                    writers: BTreeSet::from([w2.verifying_key().to_bytes()]),
                }),
                reintegration_plan: None,
                reason: "cli reconcile".to_owned(),
            },
            &[&op],
            &policy,
        )
        .unwrap();
        let res_path = dir.path().join("res.cbor");
        fs::write(&res_path, res.to_canonical_cbor().unwrap()).unwrap();

        let rec_out = run_graph_journal(&GraphJournalAction::ReconcileFork {
            store_path: store_path.clone(),
            resolution_cbor: res_path,
            quorum_m: 1,
            operator_keys: vec![hex_encode(&op.verifying_key().to_bytes())],
            reintegration_entry_files: Vec::new(),
            json: true,
        })
        .unwrap();
        assert!(rec_out.contains("\"outcome\": \"reconciled\""));
        assert!(rec_out.contains("\"successor_epoch\": 1"));

        let verify_out = run_graph_journal(&GraphJournalAction::VerifyIntegrity {
            store_path: store_path.clone(),
            journal_id: jid_hex.clone(),
            trust: "quorum".to_owned(),
            json: true,
        })
        .unwrap();
        let verify_val: serde_json::Value = serde_json::from_str(&verify_out).unwrap();
        assert_eq!(verify_val["integrity_ok"], true);
        assert_eq!(verify_val["status"], "clean");
        assert_eq!(verify_val["head_seq"], 5);
        assert!(verify_val["fork_seq"].is_null());

        let status_tsv = run_graph_journal(&GraphJournalAction::Status {
            store_path,
            journal_id: jid_hex,
            trust: "quorum".to_owned(),
            json: false,
        })
        .unwrap();
        assert!(status_tsv.contains("status\tclean"));
        assert!(status_tsv.contains("pruned_through_seq\t2"));
        assert!(status_tsv.contains("fenced_writers\t1"));
    }

    #[test]
    fn tsv_output_escapes_untrusted_pin_text_and_rejects_bad_hex() {
        assert!(parse_hex_32("not-hex", "journal_id").is_err());
        assert!(parse_trust_policy("bogus").is_err());
        let escaped = plain_field("bad\tpin\n\u{202e}spoof");
        assert!(escaped.starts_with('"'));
        assert!(!escaped.contains('\t'));
        assert!(!escaped.contains('\n'));
        assert!(!escaped.contains('\u{202e}'));
    }

    #[test]
    fn cli_pin_actions_escape_hostile_pin_ids_and_reject_controls() {
        // Kills M29 directly through run_graph_journal across PinAdd, PinList, and PinRemove.
        let dir = tempdir().unwrap();
        let store_path = dir.path().join("pins.redb");
        let w1 = key(41);
        let genesis = JournalGenesis {
            scope: JournalScope::Session {
                session_id: "cli-pins".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x41; 32]),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([w1.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 4,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(LogicalGraphId::new([1; 32]), "cli/g", "w1", &w1)
        .unwrap();
        {
            let store = GraphJournalStore::open(&store_path).unwrap();
            store.put_genesis(&genesis).unwrap();
        }
        let jid_hex = env_hex(&genesis.id);

        // PinAdd rejects ASCII and Unicode C1 control characters.
        for bad_pin in ["bad\tpin", "bad\npin", "bad\u{0085}nel"] {
            assert!(
                run_graph_journal(&GraphJournalAction::PinAdd {
                    store_path: store_path.clone(),
                    journal_id: jid_hex.clone(),
                    pin_id: bad_pin.to_owned(),
                    retain_from_seq: 1,
                    reason: "audit_hold".to_owned(),
                    created_mono_ms: 100,
                    expires_at_mono_ms: None,
                    json: false,
                })
                .is_err(),
                "expected control char pin_id {bad_pin:?} to be rejected"
            );
        }

        // PinAdd & PinList with hostile bidi override (Cf, non-Cc) must escape in TSV and preserve in JSON.
        let bidi_pin = "hold-\u{202e}spoof";
        let add_tsv = run_graph_journal(&GraphJournalAction::PinAdd {
            store_path: store_path.clone(),
            journal_id: jid_hex.clone(),
            pin_id: bidi_pin.to_owned(),
            retain_from_seq: 2,
            reason: "audit_hold".to_owned(),
            created_mono_ms: 100,
            expires_at_mono_ms: Some(500),
            json: false,
        })
        .unwrap();
        assert!(add_tsv.starts_with(&format!("{}\t", plain_field(bidi_pin))));
        assert!(add_tsv.starts_with('"'));
        assert!(!add_tsv.contains('\u{202e}'));
        assert_eq!(add_tsv.lines().count(), 1);
        assert_eq!(add_tsv.trim_end().split('\t').count(), 4);

        let add_json = run_graph_journal(&GraphJournalAction::PinAdd {
            store_path: store_path.clone(),
            journal_id: jid_hex.clone(),
            pin_id: bidi_pin.to_owned(),
            retain_from_seq: 2,
            reason: "audit_hold".to_owned(),
            created_mono_ms: 110,
            expires_at_mono_ms: Some(600),
            json: true,
        })
        .unwrap();
        let add_val: serde_json::Value = serde_json::from_str(&add_json).unwrap();
        assert_eq!(add_val["pin_id"], bidi_pin);

        let list_tsv = run_graph_journal(&GraphJournalAction::PinList {
            store_path: store_path.clone(),
            journal_id: jid_hex.clone(),
            json: false,
        })
        .unwrap();
        assert!(list_tsv.starts_with(&format!("{}\t", plain_field(bidi_pin))));
        assert!(list_tsv.starts_with('"'));
        assert!(!list_tsv.contains('\u{202e}'));
        assert_eq!(list_tsv.lines().count(), 1);

        let list_json = run_graph_journal(&GraphJournalAction::PinList {
            store_path: store_path.clone(),
            journal_id: jid_hex.clone(),
            json: true,
        })
        .unwrap();
        let list_val: serde_json::Value = serde_json::from_str(&list_json).unwrap();
        assert_eq!(list_val[0]["pin_id"], bidi_pin);

        // PinRemove escapes hostile control + bidi characters in TSV and preserves raw text in JSON.
        let hostile_rm = "bad\tpin\n\u{202e}spoof";
        let rm_tsv = run_graph_journal(&GraphJournalAction::PinRemove {
            store_path: store_path.clone(),
            journal_id: jid_hex.clone(),
            pin_id: hostile_rm.to_owned(),
            json: false,
        })
        .unwrap();
        assert_eq!(rm_tsv, format!("{}\tfalse\n", plain_field(hostile_rm)));
        assert!(rm_tsv.starts_with('"'));
        assert_eq!(rm_tsv.lines().count(), 1);
        assert_eq!(rm_tsv.trim_end().split('\t').count(), 2);
        assert!(!rm_tsv.contains('\u{202e}'));

        let rm_json = run_graph_journal(&GraphJournalAction::PinRemove {
            store_path,
            journal_id: jid_hex,
            pin_id: hostile_rm.to_owned(),
            json: true,
        })
        .unwrap();
        let rm_val: serde_json::Value = serde_json::from_str(&rm_json).unwrap();
        assert_eq!(rm_val["pin_id"], hostile_rm);
        assert_eq!(rm_val["removed"], false);
    }
}
