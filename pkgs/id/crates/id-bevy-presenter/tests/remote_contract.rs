#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_bevy_presenter::remote::{MAX_BATCHES_PER_READ, Reply, Request};
use serde_json::json;

#[test]
fn remote_request_and_reply_variants_roundtrip_via_json() {
    assert_eq!(MAX_BATCHES_PER_READ, 1024);

    let requests = vec![
        Request::Hello {
            device: json!({"kind": "pixel"}),
        },
        Request::ReadAfter {
            after: Some(5),
            max: 64,
        },
        Request::PendingAfter { after: None },
        Request::Submit {
            frame: json!({"type": "move"}),
        },
    ];
    for req in requests {
        let rt: Request = serde_json::from_str(&serde_json::to_string(&req).unwrap()).unwrap();
        assert_eq!(rt, req);
    }

    let replies = vec![
        Reply::Welcome {
            granted: vec!["Screen".to_owned()],
        },
        Reply::Refused {
            reason: "full".to_owned(),
        },
        Reply::Batches { batches: vec![] },
        Reply::Pending { pending: 3 },
        Reply::Accepted { position: 9 },
        Reply::Rejected {
            reason: "bounds".to_owned(),
        },
    ];
    for rep in replies {
        let rt: Reply = serde_json::from_str(&serde_json::to_string(&rep).unwrap()).unwrap();
        assert_eq!(rt, rep);
    }
}
