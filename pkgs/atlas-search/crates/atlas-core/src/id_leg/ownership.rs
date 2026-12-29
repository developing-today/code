//! Project only labels recorded by the ID event writer. A staging
//! unit's operator, a blob reference and message text are never owners.

use rusqlite::{Connection, OptionalExtension, Statement, Transaction};

use super::{ID_SOURCE_CLASS, event_ref};
use crate::error::{Error, Result};
use crate::launchpad::{OWNER_DIMENSION, SourceClass, source_class};
use crate::manifest::GenericLabel;
use crate::metadata::{Compatibility, item_identity, project_metadata};
use crate::metadata_identity::metadata_artifact_id;

pub(super) fn graph_key(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn stamped_author(unit: &str, source: &str, meta: &str, text: &str) -> Option<String> {
    let record = project_metadata(meta.as_bytes());
    if record.status != Compatibility::Current || !record.reports.is_empty() {
        return None;
    }
    let fields = record.fields?;
    let extras = record.extras;
    if fields.get("source")?.as_str()? != source
        || fields.get("identity")?.as_str()? != item_identity(unit, source)
        || fields.get("content_hash")?.as_str()? != metadata_artifact_id(text.as_bytes())
        || fields.get("provenance")?.get("producer")? != "stage_sweep_item"
        || extras.get("source_ref")?.as_str()? != source
        || extras.get("source_class")?.as_str()? != ID_SOURCE_CLASS.name()
    {
        return None;
    }
    let values = extras
        .get("generic_labels")?
        .get(OWNER_DIMENSION)?
        .as_array()?;
    let [value] = values.as_slice() else {
        return None;
    };
    let author = value.as_str()?;
    let (_, position) = source.rsplit_once('/')?;
    let seq = position.parse::<u64>().ok()?;
    (graph_key(author) && event_ref(author, seq) == source).then(|| author.to_owned())
}

// The classifier applies a session stamp to every returned chunk. Verify
// the exact partition, including embed-time splits, before assigning one.
// Content can invalidate attribution but can never supply an author.
fn matches_chunks(chunks: &mut Statement<'_>, source: &str, text: &str) -> rusqlite::Result<bool> {
    let mut rows = chunks.query([source])?;
    let mut remaining = text;
    let mut next = 0_i64;
    while let Some(row) = rows.next()? {
        let index: Option<i64> = row.get(0)?;
        if index != Some(next) {
            return Ok(false);
        }
        let piece: String = row.get(1)?;
        let Some(tail) = remaining.strip_prefix(piece.as_str()) else {
            return Ok(false);
        };
        remaining = tail;
        next += 1;
    }
    Ok(next > 0 && remaining.is_empty())
}

/// Resolve new ID stamps against the publisher's actual message-to-session
/// mapping. The aggregator uses the staged source as the message ID. A
/// session containing another message cannot take an event's authority.
///
/// Resolve after the final messages and chunks have landed, in the same
/// transaction. Append these rows to the publisher's complete
/// generic-label snapshot and declare [`crate::launchpad::owner_dimension`]
/// in its manifest before [`crate::manifest::publish_manifest_local`].
/// Read only a trusted ID staging unit. This never reattributes an
/// unstamped historical row, even if its source looks like an event.
///
/// # Errors
///
/// Returns an error on an incompatible staging database or failed read.
pub fn staged_owner_labels(
    staging: &Connection,
    unit_id: &str,
    publish: &Transaction<'_>,
) -> Result<Vec<GenericLabel>> {
    crate::stage::check_stage_schema(staging)?;
    let failed = |e| Error::backend(format!("id leg: reading event owner labels: {e}"));
    // Every source class in a unit shares the message ID namespace.
    // Test uniqueness before checking which leg emitted the sole item.
    let mut events = staging
        .prepare(
            "SELECT source, meta, text FROM items WHERE unit_id = ?1 \
             AND source GLOB 'id:event:*' GROUP BY source \
             HAVING count(*) = 1 AND kind = ?2 AND meta IS NOT NULL ORDER BY id",
        )
        .map_err(failed)?;
    let mut lookup = publish
        .prepare(
            "SELECT m.session_id, s.client FROM messages m JOIN sessions s ON s.id = m.session_id \
             WHERE m.id = ?1 AND s.client IS NOT NULL AND m.session_id <> '' \
             AND m.text = ?2 COLLATE BINARY \
             AND NOT EXISTS (SELECT 1 FROM messages other \
                 WHERE other.session_id = m.session_id AND other.id IS NOT m.id)",
        )
        .map_err(failed)?;
    let mut chunks = publish
        .prepare("SELECT chunk_idx, text FROM chunks WHERE message_id = ?1 ORDER BY chunk_idx")
        .map_err(failed)?;
    let mut rows = events
        .query([unit_id, ID_SOURCE_CLASS.name()])
        .map_err(failed)?;
    let mut labels = Vec::new();
    while let Some(row) = rows.next().map_err(failed)? {
        let source: String = row.get(0).map_err(failed)?;
        let meta: String = row.get(1).map_err(failed)?;
        let text: String = row.get(2).map_err(failed)?;
        let Some(author) = stamped_author(unit_id, &source, &meta, &text) else {
            continue;
        };
        let session: Option<(String, String)> = lookup
            .query_row([&source, &text], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()
            .map_err(failed)?;
        if let Some((session_id, client)) = session
            && source_class(None, Some(&client), None) == SourceClass::Graph
            && matches_chunks(&mut chunks, &source, &text).map_err(failed)?
        {
            labels.push(GenericLabel {
                session_id,
                dimension: OWNER_DIMENSION.to_string(),
                values: vec![author],
            });
        }
    }
    Ok(labels)
}
