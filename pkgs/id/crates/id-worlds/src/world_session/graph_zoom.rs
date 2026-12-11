//! Local graph viewport zoom state. Pinch samples update presentation state and
//! never become remote pointer or capability frames.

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
}

impl GraphZoomModel {
    pub fn handle(&mut self, input: ZoomInput) -> ZoomSnapshot {
        // The fixture test fails until the local gesture model is implemented.
        let _ = input;
        ZoomSnapshot {
            gesture: self.gesture,
            transform: self.transform,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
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
        transform: serde_json::Value,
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
                assert_eq!(
                    actual["transform"], checkpoint.transform,
                    "{} after {} events",
                    case.name, checkpoint.after
                );
            }
        }
    }
}
