//! Local graph viewport zoom state. Pinch samples update presentation state and
//! never become remote pointer or capability frames.

use std::collections::BTreeMap;

/// Smallest graph zoom scale.
pub const MIN_GRAPH_SCALE: f64 = 0.5;
/// Largest graph zoom scale.
pub const MAX_GRAPH_SCALE: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportTransform {
    pub offset_x: f64,
    pub offset_y: f64,
    pub scale: f64,
}

impl Default for ViewportTransform {
    fn default() -> Self {
        Self {
            offset_x: 0.0,
            offset_y: 0.0,
            scale: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ZoomGesture {
    #[default]
    Idle,
    Single {
        pointer_id: u64,
    },
    Pinch {
        first_pointer_id: u64,
        second_pointer_id: u64,
    },
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomSnapshot {
    pub gesture: ZoomGesture,
    pub transform: ViewportTransform,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ZoomInput {
    Down { pointer_id: u64, x: f64, y: f64 },
    Move { pointer_id: u64, x: f64, y: f64 },
    Up { pointer_id: u64 },
    Cancel,
}

#[derive(Clone, Copy, Debug)]
struct Point {
    x: f64,
    y: f64,
}

impl Point {
    fn midpoint(self, other: Self) -> Self {
        Self {
            x: (self.x + other.x) / 2.0,
            y: (self.y + other.y) / 2.0,
        }
    }

    fn distance(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

#[derive(Clone, Copy, Debug)]
struct PinchBaseline {
    first_pointer_id: u64,
    second_pointer_id: u64,
    centroid: Point,
    distance: f64,
    transform: ViewportTransform,
}

#[derive(Clone, Debug, Default)]
pub struct GraphZoomModel {
    transform: ViewportTransform,
    gesture: ZoomGesture,
    contacts: BTreeMap<u64, Point>,
    baseline: Option<PinchBaseline>,
    cancelled_until_empty: bool,
}

impl GraphZoomModel {
    pub fn handle(&mut self, input: ZoomInput) -> ZoomSnapshot {
        match input {
            ZoomInput::Down { pointer_id, x, y } => {
                if !x.is_finite() || !y.is_finite() {
                    return self.snapshot();
                }
                if self.cancelled_until_empty || self.contacts.contains_key(&pointer_id) {
                    self.contacts.entry(pointer_id).or_insert(Point { x, y });
                    self.cancelled_until_empty = true;
                    self.baseline = None;
                    self.gesture = ZoomGesture::Cancelled;
                    return self.snapshot();
                }
                self.contacts.insert(pointer_id, Point { x, y });
                match self.contacts.len() {
                    1 => self.gesture = ZoomGesture::Single { pointer_id },
                    2 => self.begin_pinch(),
                    _ => {
                        self.cancelled_until_empty = true;
                        self.baseline = None;
                        self.gesture = ZoomGesture::Cancelled;
                    }
                }
            }
            ZoomInput::Move { pointer_id, x, y } => {
                if !x.is_finite() || !y.is_finite() || self.cancelled_until_empty {
                    return self.snapshot();
                }
                let Some(point) = self.contacts.get_mut(&pointer_id) else {
                    return self.snapshot();
                };
                *point = Point { x, y };
                if matches!(self.gesture, ZoomGesture::Pinch { .. }) {
                    self.update_pinch();
                }
            }
            ZoomInput::Up { pointer_id } => {
                self.contacts.remove(&pointer_id);
                if self.cancelled_until_empty {
                    if self.contacts.is_empty() {
                        self.cancelled_until_empty = false;
                        self.gesture = ZoomGesture::Idle;
                    }
                    return self.snapshot();
                }
                if matches!(
                    self.gesture,
                    ZoomGesture::Pinch {
                        first_pointer_id,
                        second_pointer_id
                    } if pointer_id == first_pointer_id || pointer_id == second_pointer_id
                ) {
                    self.baseline = None;
                    self.gesture = self
                        .contacts
                        .keys()
                        .next()
                        .copied()
                        .map_or(ZoomGesture::Idle, |pointer_id| ZoomGesture::Single {
                            pointer_id,
                        });
                } else if self.gesture == (ZoomGesture::Single { pointer_id }) {
                    self.gesture = ZoomGesture::Idle;
                }
            }
            ZoomInput::Cancel => {
                self.contacts.clear();
                self.baseline = None;
                self.cancelled_until_empty = false;
                self.gesture = ZoomGesture::Idle;
            }
        }
        self.snapshot()
    }

    fn snapshot(&self) -> ZoomSnapshot {
        ZoomSnapshot {
            gesture: self.gesture,
            transform: self.transform,
        }
    }

    fn begin_pinch(&mut self) {
        let mut ids = self.contacts.keys().copied();
        let (Some(first_pointer_id), Some(second_pointer_id)) = (ids.next(), ids.next()) else {
            return;
        };
        self.gesture = ZoomGesture::Pinch {
            first_pointer_id,
            second_pointer_id,
        };
        self.baseline = None;
        self.update_pinch();
    }

    fn update_pinch(&mut self) {
        let ZoomGesture::Pinch {
            first_pointer_id,
            second_pointer_id,
        } = self.gesture
        else {
            return;
        };
        let (Some(first), Some(second)) = (
            self.contacts.get(&first_pointer_id).copied(),
            self.contacts.get(&second_pointer_id).copied(),
        ) else {
            return;
        };
        let centroid = first.midpoint(second);
        let distance = first.distance(second);
        let Some(baseline) = self.baseline else {
            if distance > 0.0 {
                self.baseline = Some(PinchBaseline {
                    first_pointer_id,
                    second_pointer_id,
                    centroid,
                    distance,
                    transform: self.transform,
                });
            }
            return;
        };
        if baseline.first_pointer_id != first_pointer_id
            || baseline.second_pointer_id != second_pointer_id
            || baseline.distance <= 0.0
        {
            return;
        }
        let requested_scale = baseline.transform.scale * distance / baseline.distance;
        let scale = requested_scale.clamp(MIN_GRAPH_SCALE, MAX_GRAPH_SCALE);
        let scale_ratio = scale / baseline.transform.scale;
        self.transform = ViewportTransform {
            offset_x: centroid.x
                - scale_ratio * (baseline.centroid.x - baseline.transform.offset_x),
            offset_y: centroid.y
                - scale_ratio * (baseline.centroid.y - baseline.transform.offset_y),
            scale,
        };
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct TraceFile {
        schema: String,
        cases: Vec<TraceCase>,
    }
    #[derive(Deserialize)]
    struct TraceCase {
        name: String,
        events: Vec<TraceInput>,
        checkpoints: Vec<Checkpoint>,
    }
    #[derive(Deserialize)]
    #[serde(tag = "type", rename_all = "snake_case")]
    enum TraceInput {
        Down { id: u64, x: f64, y: f64 },
        Move { id: u64, x: f64, y: f64 },
        Up { id: u64 },
        Cancel,
    }
    #[derive(Deserialize)]
    struct Checkpoint {
        after: usize,
        gesture: serde_json::Value,
        transform: ExpectedTransform,
    }
    #[derive(Deserialize)]
    struct ExpectedTransform {
        offset_x: f64,
        offset_y: f64,
        scale: f64,
    }

    fn snapshot_json(snapshot: ZoomSnapshot) -> serde_json::Value {
        let gesture = match snapshot.gesture {
            ZoomGesture::Idle => serde_json::json!({"kind":"idle"}),
            ZoomGesture::Single { pointer_id } => {
                serde_json::json!({"kind":"single","pointer_id":pointer_id})
            }
            ZoomGesture::Pinch {
                first_pointer_id,
                second_pointer_id,
            } => {
                serde_json::json!({"kind":"pinch","pointer_ids":[first_pointer_id,second_pointer_id]})
            }
            ZoomGesture::Cancelled => serde_json::json!({"kind":"cancelled"}),
        };
        serde_json::json!({"gesture":gesture,"transform":{"offset_x":snapshot.transform.offset_x,"offset_y":snapshot.transform.offset_y,"scale":snapshot.transform.scale}})
    }

    // Oracle: shared graph-pinch-trace/v1 fixture, which states the exact
    // focal-point-preserving transform and lifecycle after each checkpoint.
    #[test]
    fn replays_the_shared_android_and_web_pinch_trace() {
        let fixture: TraceFile = serde_json::from_str(include_str!(
            "../../../../contract/graph-pinch-trace.v1.json"
        ))
        .unwrap();
        assert_eq!(fixture.schema, "graph-pinch-trace/v1");
        for case in fixture.cases {
            let mut model = GraphZoomModel::default();
            let mut snapshots = Vec::new();
            for event in case.events {
                let input = match event {
                    TraceInput::Down { id, x, y } => ZoomInput::Down {
                        pointer_id: id,
                        x,
                        y,
                    },
                    TraceInput::Move { id, x, y } => ZoomInput::Move {
                        pointer_id: id,
                        x,
                        y,
                    },
                    TraceInput::Up { id } => ZoomInput::Up { pointer_id: id },
                    TraceInput::Cancel => ZoomInput::Cancel,
                };
                snapshots.push(snapshot_json(model.handle(input)));
            }
            for checkpoint in case.checkpoints {
                let actual = &snapshots[checkpoint.after - 1];
                assert_eq!(
                    actual["gesture"], checkpoint.gesture,
                    "{} after {} events",
                    case.name, checkpoint.after
                );
                for (field, expected) in [
                    ("offset_x", checkpoint.transform.offset_x),
                    ("offset_y", checkpoint.transform.offset_y),
                    ("scale", checkpoint.transform.scale),
                ] {
                    let observed = actual["transform"][field].as_f64().unwrap();
                    assert!(
                        (observed - expected).abs() < 1e-9,
                        "{} after {} events: {field} expected {expected}, got {observed}",
                        case.name,
                        checkpoint.after
                    );
                }
            }
        }
    }

    proptest! {
        // Oracle: for every finite starting pair and movement, presentation
        // scale remains finite and within the model's declared bounds.
        #[test]
        fn zoom_scale_stays_bounded_for_finite_contact_motion(
            first_x in -10_000.0f64..10_000.0,
            first_y in -10_000.0f64..10_000.0,
            second_x in -10_000.0f64..10_000.0,
            second_y in -10_000.0f64..10_000.0,
            moved_x in -1_000_000.0f64..1_000_000.0,
            moved_y in -1_000_000.0f64..1_000_000.0,
        ) {
            let mut model = GraphZoomModel::default();
            let _ = model.handle(ZoomInput::Down { pointer_id: 1, x: first_x, y: first_y });
            let _ = model.handle(ZoomInput::Down { pointer_id: 2, x: second_x, y: second_y });
            let snapshot = model.handle(ZoomInput::Move { pointer_id: 2, x: moved_x, y: moved_y });
            prop_assert!(snapshot.transform.scale.is_finite());
            prop_assert!((MIN_GRAPH_SCALE..=MAX_GRAPH_SCALE).contains(&snapshot.transform.scale));
            prop_assert!(snapshot.transform.offset_x.is_finite());
            prop_assert!(snapshot.transform.offset_y.is_finite());
        }
    }
}
