//! Records query and explicit selection frames for world sessions.

use std::collections::HashSet;
use std::sync::Arc;

/// Conservative per-entry byte estimate used by paginated `records` queries.
#[must_use]
const fn record_page_entry_size(key_len: usize, value_len: usize) -> usize {
    key_len.saturating_add(value_len).saturating_add(8)
}

use super::{
    JoinCapability, MAX_RECORDS_PAGE_BYTES, SelectedRecordOutcome, SelectedRecordStatus,
    ServerFrame, SessionIo, WorldHandle, WorldMetrics, WorldService, send_json,
};

/// Answer a `records_ticket` query.
pub(super) async fn records_ticket_session<I: SessionIo>(
    service: &WorldService,
    io: &mut I,
) -> Result<(), &'static str> {
    match service.records_store() {
        Some(store) => match store.read_ticket().await {
            Ok(ticket) => {
                if send_json(
                    service.frame_meter(),
                    io,
                    &ServerFrame::RecordsTicket { ticket },
                )
                .await
                {
                    Ok(())
                } else {
                    Err("connection closed")
                }
            }
            Err(_) => Err("records ticket unavailable"),
        },
        None => Err("world keeps no structured records"),
    }
}

/// Serve one bounded explicit selection (`selected_records`): a status for
/// every requested ID in request order, and values only for IDs the joined
/// capability authorized within the caller's declared object/byte limits.
///
/// An unauthorized request answers `denied` for every requested ID and
/// carries no values. The frame never contains an ID the request did not
/// name, and never carries a denial reason or any other metadata.
pub(super) async fn selected_records_session<I: SessionIo>(
    meter: &WorldMetrics,
    world: &WorldHandle,
    io: &mut I,
    token: JoinCapability,
    ids: &[String],
    max_objects: usize,
    max_bytes: usize,
    request_id: u64,
) -> Result<(), &'static str> {
    if ids.is_empty() {
        return Err("selected records need at least one ID");
    }
    if ids.len() > crate::world_caps::MAX_SELECTED_RECORDS {
        return Err("selected record ID set is too large");
    }
    let unique: HashSet<&String> = ids.iter().collect();
    if unique.len() != ids.len()
        || ids
            .iter()
            .any(|id| id.is_empty() || id.len() > crate::world_caps::MAX_SELECTED_RECORD_ID_BYTES)
    {
        return Err("selected record IDs must be unique and 1..256 UTF-8 bytes");
    }
    if max_objects > crate::world_caps::MAX_SELECTED_RECORDS
        || max_bytes > MAX_RECORDS_PAGE_BYTES
        || request_id > 9_007_199_254_740_991
    {
        return Err("selected records limits are too large");
    }

    // Never read the world state or disclose its sequence on denial.
    let authorized = world.participant_id(token).await.is_ok();
    let (sequence, records) = if authorized {
        let (sequence, records) = world.records();
        (Some(sequence), records)
    } else {
        (None, Arc::new(crate::world::Records::new()))
    };
    let mut selection: Vec<_> = ids
        .iter()
        .map(|id| SelectedRecordOutcome {
            id: id.clone(),
            status: if authorized {
                SelectedRecordStatus::OverBudget
            } else {
                SelectedRecordStatus::Denied
            },
        })
        .collect();
    let mut granted = crate::world::Records::new();
    let mut ready_bytes = 0usize;
    if authorized {
        for (index, id) in ids.iter().enumerate() {
            let Some(value) = records.get(id.as_str()) else {
                if let Some(entry) = selection.get_mut(index) {
                    entry.status = SelectedRecordStatus::Missing;
                }
                continue;
            };
            // Client budgets count encoded VALUES, identically to both planners.
            // Independently cap the entire serialized frame, including escaped
            // IDs, status entries, keys and the response envelope.
            let size = serde_json::to_vec(value)
                .ok()
                .ok_or("record encoding failed")?
                .len();
            if granted.len() >= max_objects || size > max_bytes.saturating_sub(ready_bytes) {
                continue;
            }
            granted.insert(id.clone(), value.clone());
            if let Some(entry) = selection.get_mut(index) {
                entry.status = SelectedRecordStatus::Granted;
            }
            let encoded = serde_json::to_vec(&ServerFrame::SelectedRecords {
                request_id,
                sequence,
                selection: selection.clone(),
                records: granted.clone(),
            })
            .ok()
            .ok_or("record encoding failed")?;
            if encoded.len() > MAX_RECORDS_PAGE_BYTES {
                granted.remove(id.as_str());
                if let Some(entry) = selection.get_mut(index) {
                    entry.status = SelectedRecordStatus::OverBudget;
                }
            } else {
                ready_bytes = ready_bytes.saturating_add(size);
            }
        }
    }
    if !send_json(
        meter,
        io,
        &ServerFrame::SelectedRecords {
            request_id,
            sequence,
            selection,
            records: granted,
        },
    )
    .await
    {
        return Err("connection closed");
    }
    Ok(())
}

/// Serve one paginated `records` query.
pub(super) async fn records_session<I: SessionIo>(
    meter: &WorldMetrics,
    world: &WorldHandle,
    io: &mut I,
    token: JoinCapability,
    prefix: Option<&str>,
    after: Option<&str>,
) -> Result<(), &'static str> {
    if world.participant_id(token).await.is_err() {
        return Err("join denied");
    }
    let (sequence, records) = world.records();
    let mut page = crate::world::Records::new();
    let mut used = 0usize;
    let mut last_included: Option<String> = None;
    let mut more = false;
    for (key, value) in records.iter() {
        if let Some(prefix) = prefix
            && !key.starts_with(prefix)
        {
            continue;
        }
        if let Some(after) = after
            && key.as_str() <= after
        {
            continue;
        }
        let value_len = serde_json::to_vec(value).map_or(0, |v| v.len());
        let size = record_page_entry_size(key.len(), value_len);
        if used.saturating_add(size) > MAX_RECORDS_PAGE_BYTES {
            // `next_after` is exclusive on the client, so it must be the
            // last key *included* here; anything else would skip a record.
            if page.is_empty() {
                return Err("a record is too large to serve in one page");
            }
            more = true;
            break;
        }
        used = used.saturating_add(size);
        last_included = Some(key.clone());
        page.insert(key.clone(), value.clone());
    }
    let next_after = more.then_some(last_included).flatten();
    if !send_json(
        meter,
        io,
        &ServerFrame::Records {
            sequence,
            records: page,
            next_after,
        },
    )
    .await
    {
        return Err("connection closed");
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn record_page_entry_size_saturates_and_exceeds_inputs(
            key_len in any::<usize>(),
            value_len in any::<usize>(),
        ) {
            let size = record_page_entry_size(key_len, value_len);
            prop_assert!(size >= 8);
            prop_assert!(size >= key_len);
            prop_assert!(size >= value_len);
            if let Some(exact) = key_len.checked_add(value_len).and_then(|n| n.checked_add(8)) {
                prop_assert_eq!(size, exact);
            } else {
                prop_assert_eq!(size, usize::MAX);
            }
        }

        #[test]
        fn record_page_entry_size_is_monotonic_in_both_arguments(
            k1 in 0usize..=1_000_000,
            k_delta in 0usize..=1_000_000,
            v1 in 0usize..=1_000_000,
            v_delta in 0usize..=1_000_000,
        ) {
            let base = record_page_entry_size(k1, v1);
            let grown = record_page_entry_size(k1 + k_delta, v1 + v_delta);
            prop_assert_eq!(grown, base + k_delta + v_delta);
        }

        #[test]
        fn page_budget_saturation_never_wraps_on_large_entries(
            used in 0usize..=MAX_RECORDS_PAGE_BYTES,
            key_len in any::<usize>(),
            value_len in any::<usize>(),
        ) {
            let size = record_page_entry_size(key_len, value_len);
            let total = used.saturating_add(size);
            prop_assert!(total >= used);
            prop_assert!(total >= size);
            if size > MAX_RECORDS_PAGE_BYTES {
                prop_assert!(total > MAX_RECORDS_PAGE_BYTES);
            }
        }

        #[test]
        fn selected_record_outcome_serializes_id_and_status(
            id in ".{1,64}",
            status in prop_oneof![
                Just(SelectedRecordStatus::Granted),
                Just(SelectedRecordStatus::Missing),
                Just(SelectedRecordStatus::OverBudget),
                Just(SelectedRecordStatus::Denied),
            ],
        ) {
            let outcome = SelectedRecordOutcome {
                id: id.clone(),
                status,
            };
            let val = serde_json::to_value(&outcome).unwrap();
            prop_assert_eq!(val.get("id").and_then(serde_json::Value::as_str), Some(id.as_str()));
            prop_assert!(val.get("status").and_then(serde_json::Value::as_str).is_some());
        }
    }
}
