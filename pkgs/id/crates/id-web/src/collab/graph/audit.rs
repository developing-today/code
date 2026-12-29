//! Cold document fold checker. Never classify an unsigned or live session.
use anyhow::{Context as _, Result, ensure};
use id_core::hex::hex_encode;
use id_store::collab_graph::audit::{Pins, Recording};
use serde::Serialize;

use super::{
    Access, Batch, GraphHost, SignedBatch, View, advance, canonical, fold_frame, mode,
    permitted_author, snapshot_bytes,
};

/// Independent custody evidence. A failed lookup establishes neither state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Availability {
    /// A surviving copy was independently confirmed.
    Elsewhere,
    /// No copy survives according to the authenticated custody evidence.
    Lost,
}

/// One contiguous missing range in both the author and session logs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gap {
    /// Verified author identity.
    pub author: String,
    /// First absent author position inclusive.
    pub first: u64,
    /// Last absent author position inclusive.
    pub last: u64,
    /// First absent host position inclusive.
    pub start: u64,
    /// Last absent host position inclusive.
    pub end: u64,
    /// Status from the independent custody layer.
    pub availability: Availability,
}

/// A class is assigned only after signed closure. Live is captured-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Class {
    /// Class 1. The full signed stream folded.
    Deterministic,
    /// Class 2. Only the verified prefix is safe to display.
    Approximation,
    /// Class 3. At least one missing body no longer exists.
    Unrepeatable,
}

/// Authorized observation. The serving node comes from the transport.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Honest classification of this closed session.
    pub class: Class,
    /// Missing ranges. Empty only for a complete fold.
    pub gaps: Vec<Gap>,
    /// Host key from the verified session receipt.
    pub host: String,
    /// Independently authenticated serving peer.
    pub served_by: String,
    /// Verified authorship, authorization references, order and hashes.
    pub batches: Vec<Batch>,
    /// End version of the verified prefix. Never supplied for Class 3.
    pub version: Option<u64>,
}

/// The exact canonical PM bytes, kept separate from the metadata.
pub struct Outcome {
    /// Authenticated status and evidence.
    pub report: Report,
    /// Full Class 1 output, bounded Class 2 prefix, or None for Class 3.
    pub bytes: Option<Vec<u8>>,
}

/// From the trusted embedding application, never the recording.
#[derive(Clone, Copy)]
pub struct Reader {
    /// Authenticated current account.
    pub viewer: [u8; 32],
    /// Transport identity of the serving peer.
    pub served_by: [u8; 32],
    /// Pinned for a witnessed owner-only collection.
    pub owner: Option<[u8; 32]>,
}

fn missing(gaps: &mut Vec<Gap>, batch: &Batch, status: Availability) {
    if let Some(last) = gaps.last_mut().filter(|g| {
        g.author == batch.author
            && g.availability == status
            && g.last.checked_add(1) == Some(batch.author_sequence)
            && g.end.checked_add(1) == Some(batch.sequence)
    }) {
        last.last = batch.author_sequence;
        last.end = batch.sequence;
    } else {
        gaps.push(Gap {
            author: batch.author.clone(),
            first: batch.author_sequence,
            last: batch.author_sequence,
            start: batch.sequence,
            end: batch.sequence,
            availability: status,
        });
    }
}

/// Recheck live permission, signed close, headers, historical authority and
/// each step through the first missing body. Malformed data or unknown
/// authority is always a verification failure.
pub fn replay(
    host: &dyn GraphHost,
    evidence: &Recording,
    pins: Pins<'_>,
    reader: Reader,
    predecessor: impl Fn(&Batch) -> bool,
    custody: impl Fn(&Batch) -> Option<Availability>,
) -> Result<Outcome> {
    let d = &evidence.descriptor;
    let opening = pins.opening;
    let allowed = || {
        reader.owner.is_none_or(|o| o == reader.viewer)
            && d.id().is_ok_and(|doc| doc == opening.doc)
            && host.authorize(d, Access::Open(opening, pins.initial, pins.initial))
            && host.authorize(d, Access::Read(opening, &reader.viewer))
    };
    ensure!(allowed(), "read denied");
    let batches = evidence.verify(pins, predecessor)?;
    let editor = mode(d)?;
    let mut state = View {
        checkpoint: pins.initial.clone(),
        pm: serde_json::from_slice(&evidence.bytes)?,
        version: opening.initial_version,
        through: None,
    };
    canonical(host, d, &state.pm)?;
    let mut gaps = Vec::new();
    for (op, batch) in evidence.operations.iter().zip(&batches) {
        let i = batch.sequence;
        ensure!(
            permitted_author(reader.owner, batch)
                && host.authorize(d, Access::Replay(opening, batch)),
            "batch {i}: historical authority missing"
        );
        match &op.frame {
            None => {
                let availability = custody(batch)
                    .with_context(|| format!("batch {i}: body availability unknown"))?;
                missing(&mut gaps, batch, availability);
            }
            Some(frame) if gaps.is_empty() => {
                let signed = SignedBatch {
                    header: op.header.clone(),
                    frame: frame.clone(),
                };
                let (_, steps, _) = signed.decode()?;
                let pm = fold_frame(host, d, editor, &state, batch, &steps, frame)
                    .with_context(|| format!("batch {i}: editor fold failed"))?;
                advance(&mut state, batch, pm);
            }
            Some(_) => {} // Body commitment verified, predecessor unavailable.
        }
    }
    let class = if gaps.is_empty() {
        Class::Deterministic
    } else if gaps.iter().any(|g| g.availability == Availability::Lost) {
        Class::Unrepeatable
    } else {
        Class::Approximation
    };
    let display = class != Class::Unrepeatable;
    let bytes = display.then(|| snapshot_bytes(&state.pm)).transpose()?;
    ensure!(allowed(), "read withdrawn");
    let report = Report {
        class,
        gaps,
        host: opening.host.clone(),
        served_by: hex_encode(&reader.served_by),
        batches,
        version: display.then_some(state.version),
    };
    Ok(Outcome { report, bytes })
}
