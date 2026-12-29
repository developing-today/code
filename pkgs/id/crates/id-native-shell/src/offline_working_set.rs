//! Request-scoped readiness projection for saved offline working sets.
//!
//! Results contain selected IDs and status codes only. They never carry
//! record values, denial reasons, or metadata from unselected records.

use std::io::{self, Write};

use serde::{Deserialize, Serialize};

/// One app-declared bounded request. ID order also determines budget order.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// Requested record IDs in deterministic priority order.
    pub ids: Vec<String>,
    /// Maximum number of records that can be ready.
    #[serde(rename = "maxObjects")]
    pub max_objects: usize,
    /// Maximum encoded bytes that can be ready.
    #[serde(rename = "maxBytes")]
    pub max_bytes: usize,
}

/// Request-scoped authorization and local readback facts for one ID.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    /// Requested ID.
    pub id: String,
    /// Live authorization outcome, or `unverified` when no live result exists.
    pub authorization: Authorization,
    /// Whether a local readback found the value.
    #[serde(rename = "locallyAvailable")]
    pub locally_available: bool,
    /// Trusted encoded byte size; ignored for denied, missing, and unverified IDs.
    pub bytes: usize,
}

/// Per-ID live authorization outcome.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Authorization {
    /// The request-scoped live check authorized this ID.
    Granted,
    /// The request-scoped live check explicitly denied this ID.
    Denied,
    /// The request-scoped live check found no record for this ID.
    Missing,
    /// There is no current live authorization result.
    Unverified,
    /// The authorized value could not fit the request's declared bounds.
    OverBudget,
}

/// One wire status returned by `selected_records`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectedStatus {
    Granted,
    Missing,
    Denied,
    OverBudget,
}

/// The status-only portion of a `selected_records` response.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SelectedOutcome {
    pub id: String,
    pub status: SelectedStatus,
}

/// Turn a live response plus local readback into planner facts. The response
/// must exactly cover the requested IDs in order and may carry values only
/// for granted IDs; violations fail closed instead of becoming readiness.
pub fn observations_from_selected_response(
    request: &Request,
    selection: &[SelectedOutcome],
    live_records: &std::collections::BTreeMap<String, serde_json::Value>,
    locally_saved: &std::collections::BTreeMap<String, serde_json::Value>,
) -> Result<Vec<Observation>, String> {
    if !valid_selected_request(request)
        || selection.len() != request.ids.len()
        || selection
            .iter()
            .zip(&request.ids)
            .any(|(item, id)| item.id != *id)
    {
        return Err("selected records response does not match requested IDs".to_string());
    }
    if live_records.keys().any(|id| !request.ids.contains(id))
        || live_records.keys().any(|id| {
            selection
                .iter()
                .find(|item| item.id == *id)
                .map_or(true, |item| item.status != SelectedStatus::Granted)
        })
        || selection.iter().any(|item| {
            (item.status == SelectedStatus::Granted) != live_records.contains_key(&item.id)
        })
        || locally_saved.keys().any(|id| !request.ids.contains(id))
    {
        return Err("selected records response values do not match granted IDs".to_string());
    }
    selection
        .iter()
        .map(|item| {
            let authorization = match item.status {
                SelectedStatus::Granted => Authorization::Granted,
                SelectedStatus::Missing => Authorization::Missing,
                SelectedStatus::Denied => Authorization::Denied,
                SelectedStatus::OverBudget => Authorization::OverBudget,
            };
            let bytes = match live_records.get(&item.id) {
                Some(value) => {
                    let mut count = EncodedByteCount::default();
                    serde_json::to_writer(&mut count, value).map_err(|error| error.to_string())?;
                    count.0
                }
                None => 0,
            };
            Ok(Observation {
                id: item.id.clone(),
                authorization,
                locally_available: live_records
                    .get(&item.id)
                    .is_some_and(|value| locally_saved.get(&item.id) == Some(value)),
                bytes,
            })
        })
        .collect()
}

// Preserve serde_json's exact compact encoding without storing its output.
#[derive(Default)]
struct EncodedByteCount(usize);

impl Write for EncodedByteCount {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .ok_or_else(|| io::Error::other("encoded JSON byte count overflow"))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn valid_selected_request(request: &Request) -> bool {
    !request.ids.is_empty()
        && request.ids.len() <= 64
        && request
            .ids
            .iter()
            .all(|id| !id.is_empty() && id.len() <= 256)
        && request
            .ids
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            == request.ids.len()
        && request.max_objects <= 64
        && request.max_bytes <= 786_432
}

/// Plan a saved selection using only the IDs found in its local readback.
///
/// This entry point cannot reuse a prior grant or inspect stored record
/// values. Present IDs are offline-unverified and consume no ready budget.
/// Callers should pass readback IDs scoped to this request, not a global cache.
///
/// # Errors
/// Returns an error for an invalid portable selection, a duplicate readback
/// ID, or a readback ID outside the request.
pub fn plan_offline_presence(request: &Request, saved_ids: &[String]) -> Result<Plan, String> {
    if !valid_selected_request(request) {
        return Err("invalid portable working set selection".to_string());
    }
    let requested: std::collections::BTreeSet<_> = request.ids.iter().map(String::as_str).collect();
    if saved_ids.len() > request.ids.len()
        || saved_ids.iter().any(|id| !requested.contains(id.as_str()))
    {
        return Err("offline readback does not match requested IDs".to_string());
    }
    let facts: Vec<_> = saved_ids
        .iter()
        .map(|id| Observation {
            id: id.clone(),
            authorization: Authorization::Unverified,
            locally_available: true,
            bytes: 0,
        })
        .collect();
    plan(request, &facts, true)
}

/// The status shown for a selected record.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Live authorized and present in verified local readback within limits.
    Ready,
    /// Absent from the live response or local readback.
    Missing,
    /// Explicitly denied by the request-scoped live authorization result.
    Denied,
    /// Authorized and present but exceeds the declared limits.
    OverBudget,
    /// Present locally without a current live authorization result.
    OfflineUnverified,
}

impl Status {
    /// Returns `true` when the record is live-authorized, locally present, and within budget.
    #[must_use]
    pub const fn is_ready(&self) -> bool {
        matches!(self, Self::Ready)
    }

    /// Returns `true` when the record is present locally without live authorization.
    #[must_use]
    pub const fn is_offline_unverified(&self) -> bool {
        matches!(self, Self::OfflineUnverified)
    }
}

/// One ID/status result; never contains a record value or denial metadata.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// Selected ID.
    pub id: String,
    /// Status only.
    pub status: Status,
}

/// Aggregate counts from one request-scoped readiness projection.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// Results in request order.
    pub items: Vec<Item>,
    /// Number of requested IDs.
    #[serde(rename = "requestedObjects")]
    pub requested_objects: usize,
    /// Number of IDs with live verified readiness.
    #[serde(rename = "readyObjects")]
    pub ready_objects: usize,
    /// Encoded bytes of ready IDs only.
    #[serde(rename = "readyBytes")]
    pub ready_bytes: usize,
    /// Declared object limit.
    #[serde(rename = "maxObjects")]
    pub max_objects: usize,
    /// Declared byte limit.
    #[serde(rename = "maxBytes")]
    pub max_bytes: usize,
}

impl Plan {
    /// Remaining object slots available under `max_objects`.
    #[must_use]
    pub const fn remaining_objects(&self) -> usize {
        self.max_objects.saturating_sub(self.ready_objects)
    }

    /// Remaining encoded byte budget available under `max_bytes`.
    #[must_use]
    pub const fn remaining_bytes(&self) -> usize {
        self.max_bytes.saturating_sub(self.ready_bytes)
    }

    /// Count projected items matching `status`.
    #[must_use]
    pub fn count_with_status(&self, status: &Status) -> usize {
        self.items
            .iter()
            .filter(|item| &item.status == status)
            .count()
    }

    /// Returns `true` when at least one record was requested and every requested record is ready.
    #[must_use]
    pub const fn is_all_ready(&self) -> bool {
        self.requested_objects > 0 && self.ready_objects == self.requested_objects
    }

    /// Returns `true` when any item is locally present but unverified offline.
    #[must_use]
    pub fn has_offline_unverified(&self) -> bool {
        self.items
            .iter()
            .any(|item| item.status.is_offline_unverified())
    }

    /// Look up the projected status for a specific requested record ID.
    #[must_use]
    pub fn status_for(&self, id: &str) -> Option<&Status> {
        self.items
            .iter()
            .find(|item| item.id == id)
            .map(|item| &item.status)
    }
}

/// Compute deterministic status-only outcomes from a request and its facts.
///
/// # Errors
/// Returns an error if IDs are empty or duplicated, inventory IDs are
/// duplicated, or an authorized byte count overflows aggregate accounting.
pub fn plan(
    request: &Request,
    observations: &[Observation],
    offline: bool,
) -> Result<Plan, String> {
    if request.ids.iter().any(String::is_empty)
        || request
            .ids
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            != request.ids.len()
    {
        return Err("request IDs must be non-empty and unique".to_string());
    }
    let mut by_id = std::collections::HashMap::new();
    for observation in observations {
        if observation.id.is_empty() || by_id.insert(observation.id.as_str(), observation).is_some()
        {
            return Err("observation IDs must be non-empty and unique".to_string());
        }
    }

    let mut ready_objects = 0;
    let mut ready_bytes = 0;
    let mut items = Vec::with_capacity(request.ids.len());
    for id in &request.ids {
        let status = match by_id.get(id.as_str()) {
            None => Status::Missing,
            Some(observation) if offline => {
                if observation.locally_available {
                    Status::OfflineUnverified
                } else {
                    Status::Missing
                }
            }
            Some(observation) => match observation.authorization {
                Authorization::Denied => Status::Denied,
                Authorization::Missing => Status::Missing,
                Authorization::Unverified => Status::OfflineUnverified,
                Authorization::OverBudget => Status::OverBudget,
                Authorization::Granted if !observation.locally_available => Status::Missing,
                Authorization::Granted
                    if ready_objects >= request.max_objects
                        || observation.bytes > request.max_bytes.saturating_sub(ready_bytes) =>
                {
                    Status::OverBudget
                }
                Authorization::Granted => {
                    ready_objects += 1;
                    ready_bytes = ready_bytes
                        .checked_add(observation.bytes)
                        .ok_or_else(|| "ready byte count overflow".to_string())?;
                    Status::Ready
                }
            },
        };
        items.push(Item {
            id: id.clone(),
            status,
        });
    }
    Ok(Plan {
        items,
        requested_objects: request.ids.len(),
        ready_objects,
        ready_bytes,
        max_objects: request.max_objects,
        max_bytes: request.max_bytes,
    })
}

#[cfg(test)]
mod offline_presence_tests {
    use super::{Authorization, Observation, Request, Status, plan, plan_offline_presence};

    fn selected() -> Request {
        Request {
            ids: vec!["map".to_string(), "note".to_string()],
            max_objects: 2,
            max_bytes: 64,
        }
    }

    #[test]
    fn offline_presence_never_claims_ready_from_a_saved_id() -> Result<(), String> {
        let actual = plan_offline_presence(&selected(), &["note".to_string()])?;
        assert_eq!(actual.items[0].status, Status::Missing);
        assert_eq!(actual.items[1].status, Status::OfflineUnverified);
        assert_eq!((actual.ready_objects, actual.ready_bytes), (0, 0));
        Ok(())
    }

    #[test]
    fn offline_presence_requires_bounded_request_and_scoped_unique_readback() {
        assert!(plan_offline_presence(&selected(), &["other".to_string()]).is_err());
        assert!(
            plan_offline_presence(&selected(), &["note".to_string(), "note".to_string()]).is_err()
        );
        let mut unsupported = selected();
        unsupported.max_objects = 65;
        assert!(plan_offline_presence(&unsupported, &[]).is_err());
    }

    #[test]
    fn plan_and_status_queries_report_readiness_and_remaining_budget() -> Result<(), String> {
        let offline = plan_offline_presence(&selected(), &["note".to_string()])?;
        assert!(!offline.is_all_ready());
        assert!(offline.has_offline_unverified());
        assert_eq!(offline.remaining_objects(), 2);
        assert_eq!(offline.remaining_bytes(), 64);
        assert_eq!(offline.count_with_status(&Status::OfflineUnverified), 1);
        assert_eq!(offline.count_with_status(&Status::Missing), 1);
        assert!(
            offline
                .status_for("note")
                .is_some_and(Status::is_offline_unverified)
        );
        assert_eq!(offline.status_for("absent"), None);

        let live = plan(
            &selected(),
            &[
                Observation {
                    id: "map".to_string(),
                    authorization: Authorization::Granted,
                    locally_available: true,
                    bytes: 20,
                },
                Observation {
                    id: "note".to_string(),
                    authorization: Authorization::Granted,
                    locally_available: true,
                    bytes: 12,
                },
            ],
            false,
        )?;
        assert!(live.is_all_ready());
        assert!(!live.has_offline_unverified());
        assert_eq!(live.remaining_objects(), 0);
        assert_eq!(live.remaining_bytes(), 32);
        assert_eq!(live.count_with_status(&Status::Ready), 2);
        assert!(live.status_for("map").is_some_and(Status::is_ready));
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    #[test]
    fn offline_working_set_structs_reject_unknown_fields() {
        let req_ok: Request =
            serde_json::from_str(r#"{"ids":["a"],"maxObjects":1,"maxBytes":64}"#).unwrap();
        assert_eq!(req_ok.ids, vec!["a".to_string()]);
        let req_err = serde_json::from_str::<Request>(
            r#"{"ids":["a"],"maxObjects":1,"maxBytes":64,"bypassBudget":true}"#,
        )
        .unwrap_err();
        assert!(req_err.to_string().contains("unknown field"));

        let obs_err = serde_json::from_str::<Observation>(
            r#"{"id":"a","authorization":"granted","locallyAvailable":true,"bytes":8,"extra":1}"#,
        )
        .unwrap_err();
        assert!(obs_err.to_string().contains("unknown field"));

        let sel_err = serde_json::from_str::<SelectedOutcome>(
            r#"{"id":"a","status":"granted","value":"leaked"}"#,
        )
        .unwrap_err();
        assert!(sel_err.to_string().contains("unknown field"));

        let item_err = serde_json::from_str::<Item>(
            r#"{"id":"a","status":"denied","reason":"leaked_policy"}"#,
        )
        .unwrap_err();
        assert!(item_err.to_string().contains("unknown field"));

        let plan_err = serde_json::from_str::<Plan>(
            r#"{
                "items":[{"id":"a","status":"ready"}],
                "requestedObjects":1,
                "readyObjects":1,
                "readyBytes":8,
                "maxObjects":1,
                "maxBytes":64,
                "extra":true
            }"#,
        )
        .unwrap_err();
        assert!(plan_err.to_string().contains("unknown field"));
    }
}
