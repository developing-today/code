#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use id_directory::seitan::freshness::{DEFAULT_WINDOW, Freshness};

#[test]
fn freshness_precedence_inviter_over_world_over_server_over_default() {
    let default_only = Freshness {
        server: None,
        world: None,
        inviter: None,
    };
    assert_eq!(default_only.window(), DEFAULT_WINDOW);

    let server_set = Freshness {
        server: Some(Duration::from_secs(120)),
        world: None,
        inviter: None,
    };
    assert_eq!(server_set.window(), Duration::from_secs(120));

    let world_set = Freshness {
        server: Some(Duration::from_secs(120)),
        world: Some(Duration::from_secs(60)),
        inviter: None,
    };
    assert_eq!(world_set.window(), Duration::from_secs(60));

    let inviter_set = Freshness {
        server: Some(Duration::from_secs(120)),
        world: Some(Duration::from_secs(60)),
        inviter: Some(Duration::from_secs(15)),
    };
    assert_eq!(inviter_set.window(), Duration::from_secs(15));
}
