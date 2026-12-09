#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_queue::live_overlay::{LIVE_OVERLAY_TTL_SECONDS, LiveOverlay, OfferReport};

#[test]
fn live_overlay_records_filters_and_prunes_by_ttl() {
    assert_eq!(LIVE_OVERLAY_TTL_SECONDS, 120);

    let mut overlay = LiveOverlay::new();
    assert_eq!(overlay.host_count(), 0);

    overlay.record(
        "host-a",
        OfferReport {
            offer: "gpu-0".to_owned(),
            seen_at: 1000,
            load: Some(0.25),
            healthy: Some(true),
        },
    );
    assert_eq!(overlay.host_count(), 1);

    let view = overlay.selection_view("host-a", 1050);
    assert_eq!(view.len(), 1);
    assert_eq!(view[0].offer, "gpu-0");
    assert!(!view[0].load_label().is_empty());

    assert!(overlay.selection_view_within("host-a", 1200, 120).is_empty());

    let pruned = overlay.prune(1200);
    assert_eq!(pruned, 1);
    assert_eq!(overlay.host_count(), 0);
}
