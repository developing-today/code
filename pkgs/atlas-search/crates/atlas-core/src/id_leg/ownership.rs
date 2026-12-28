//! Project only labels recorded by the ID event writer. A staging
//! unit's operator, a blob reference and message text are never owners.

use rusqlite::{Connection, OptionalExtension, Transaction};

use super::{ID_SOURCE_CLASS, event_ref};
use crate::error::{Error, Result};
use crate::launchpad::{OWNER_DIMENSION, SourceClass, source_class};
use crate::manifest::GenericLabel;
use crate::metadata::{Compatibility, project_metadata};

pub(super) fn graph_key(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn stamped_author(source: &str, meta: &str) -> Option<String> {
    let record = project_metadata(meta.as_bytes());
    if record.status != Compatibility::Current || !record.reports.is_empty() {
        return None;
    }
    let fields = record.fields?;
    let extras = record.extras;
    if fields.get("source")?.as_str()? != source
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

/// Resolve new ID stamps against the publisher's actual message-to-session
/// mapping. The aggregator uses the staged source as the message ID. A
/// session containing another message cannot take an event's authority.
///
/// In the same transaction, append these rows to the publisher's complete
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
    let mut events = staging
        .prepare(
            "SELECT source, meta FROM items WHERE unit_id = ?1 AND kind = ?2 \
             AND source IS NOT NULL GROUP BY source \
             HAVING count(*) = 1 AND meta IS NOT NULL ORDER BY id",
        )
        .map_err(failed)?;
    let mut lookup = publish
        .prepare(
            "SELECT m.session_id, s.client FROM messages m JOIN sessions s ON s.id = m.session_id \
             WHERE m.id = ?1 AND s.client IS NOT NULL AND m.session_id <> '' \
             AND NOT EXISTS (SELECT 1 FROM messages other \
                 WHERE other.session_id = m.session_id AND other.id <> m.id)",
        )
        .map_err(failed)?;
    let mut rows = events
        .query([unit_id, ID_SOURCE_CLASS.name()])
        .map_err(failed)?;
    let mut labels = Vec::new();
    while let Some(row) = rows.next().map_err(failed)? {
        let source: String = row.get(0).map_err(failed)?;
        let meta: String = row.get(1).map_err(failed)?;
        let Some(author) = stamped_author(&source, &meta) else {
            continue;
        };
        let session: Option<(String, String)> = lookup
            .query_row([source], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()
            .map_err(failed)?;
        if let Some((session_id, client)) = session
            && source_class(None, Some(&client), None) == SourceClass::Graph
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
