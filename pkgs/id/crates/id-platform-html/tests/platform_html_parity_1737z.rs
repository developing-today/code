//! Integration tests for `id-platform-html` app registry and HTML5 rendering parity.

use std::sync::{Arc, Mutex};

use id_platform_html::{HtmlAppDriver, HtmlPlatformState, render_view_to_html};

struct CounterDriver {
    count: Mutex<i64>,
}

impl HtmlAppDriver for CounterDriver {
    fn view(&self) -> String {
        let value = self.count.lock().map_or(0, |g| *g);
        format!("count={value}")
    }

    fn handle_input(&self, input: &str) -> String {
        if let Ok(mut guard) = self.count.lock() {
            if input.trim() == "inc" {
                *guard += 1;
            }
        }
        self.view()
    }
}

#[test]
fn html_platform_state_tracks_sorted_apps_and_idempotent_unregister() {
    let state = HtmlPlatformState::new();
    assert!(state.is_empty());
    assert_eq!(state.len(), 0);
    assert!(!state.contains("alpha"));
    assert!(format!("{state:?}").contains("app_count: 0"));

    let beta = Arc::new(CounterDriver {
        count: Mutex::new(0),
    });
    let alpha = Arc::new(CounterDriver {
        count: Mutex::new(10),
    });
    state.register("beta", beta);
    state.register("alpha", alpha);

    assert!(!state.is_empty());
    assert_eq!(state.len(), 2);
    assert!(state.contains("alpha"));
    assert!(state.contains("beta"));
    assert_eq!(state.app_ids(), vec!["alpha".to_owned(), "beta".to_owned()]);
    assert!(format!("{state:?}").contains("app_count: 2"));

    assert!(state.unregister("alpha"));
    assert!(!state.unregister("alpha"));
    assert_eq!(state.len(), 1);
    assert_eq!(state.app_ids(), vec!["beta".to_owned()]);
}

#[test]
fn html_app_driver_and_plain_text_html_lowering_escape_untrusted_markup() {
    let driver = CounterDriver {
        count: Mutex::new(0),
    };
    assert_eq!(driver.view(), "count=0");
    assert_eq!(driver.handle_input("inc"), "count=1");
    assert_eq!(driver.handle_input("noop"), "count=1");

    let html = render_view_to_html(
        "super-roc",
        "<script>alert(1)</script> & count=1",
        "/native/super-roc",
    );
    assert!(html.contains("<!DOCTYPE html>") || html.contains("<html"));
    assert!(html.contains("/native/super-roc"));
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(html.contains("count=1"));
}
