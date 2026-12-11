//! Contract tests for `fleet_agent::enroll`.

use fleet_agent::enroll::{Leg, ModelStamp, rungs};

fn leg(name: &'static str, ok: bool, route: Option<&'static str>) -> Leg {
    Leg {
        name,
        ok,
        detail: if ok {
            "ok".to_string()
        } else {
            "down".to_string()
        },
        needs: "test prerequisite",
        route,
    }
}

#[test]
fn model_stamp_equality_and_clone() {
    let stamp = ModelStamp {
        provider: "google".to_string(),
        model: "gemini-2.5-pro".to_string(),
        variant: Some("preview".to_string()),
    };
    let cloned = stamp.clone();
    assert_eq!(stamp, cloned);
    assert_eq!(stamp.provider, "google");
    assert_eq!(stamp.model, "gemini-2.5-pro");
    assert_eq!(stamp.variant.as_deref(), Some("preview"));
}

#[test]
fn rungs_reflects_leg_availability() {
    let all_up = vec![
        leg("bridge", true, None),
        leg("queue", true, None),
        leg("github", true, Some("fleet")),
        leg("laptop", true, None),
    ];
    let up_json = rungs(&all_up);
    assert!(up_json.is_object(), "rungs() must return a JSON object");

    let all_down = vec![
        leg("bridge", false, None),
        leg("queue", false, None),
        leg("github", false, None),
        leg("laptop", false, None),
    ];
    let down_json = rungs(&all_down);
    assert!(down_json.is_object());
    assert_ne!(up_json, down_json);
}

#[test]
fn rungs_handles_empty_leg_slice() {
    let empty = rungs(&[]);
    assert!(empty.is_object());
}
