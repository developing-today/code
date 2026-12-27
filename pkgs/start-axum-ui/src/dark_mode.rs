use leptos::*;
use leptos_meta::Meta;
use leptos_router::ActionForm;

#[server(ToggleDarkMode, "/api")]
pub async fn toggle_dark_mode(cx: Scope, prefers_dark: bool) -> Result<bool, ServerFnError> {
    use leptos_axum::ResponseOptions;

    Ok(
        toggle_dark_mode_with_response(use_context::<ResponseOptions>(cx).as_ref(), prefers_dark)
            .await,
    )
}

#[cfg(feature = "ssr")]
fn dark_mode_cookie(prefers_dark: bool) -> hyper::header::HeaderValue {
    hyper::header::HeaderValue::from_str(&format!("darkmode={prefers_dark}"))
        .expect("dark-mode preference is a valid cookie value")
}

#[cfg(feature = "ssr")]
async fn toggle_dark_mode_with_response(
    response: Option<&leptos_axum::ResponseOptions>,
    prefers_dark: bool,
) -> bool {
    use hyper::header::SET_COOKIE;

    if let Some(response) = response {
        response.append_header(SET_COOKIE, dark_mode_cookie(prefers_dark));
    }
    prefers_dark
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::{dark_mode_cookie, toggle_dark_mode_with_response};
    use hyper::header::SET_COOKIE;
    use std::sync::Arc;

    struct NoopWake;

    impl std::task::Wake for NoopWake {
        fn wake(self: Arc<Self>) {}
    }

    #[test]
    fn dark_mode_cookie_persists_the_value_read_by_ssr() {
        let cookie = dark_mode_cookie(true);

        assert_eq!(cookie.to_str().unwrap(), "darkmode=true");
        let response = leptos_axum::ResponseOptions::default();
        response.append_header(SET_COOKIE, cookie);
        assert_eq!(
            response.0.read().unwrap().headers[SET_COOKIE]
                .to_str()
                .unwrap(),
            "darkmode=true"
        );
    }

    #[test]
    fn dark_mode_cookie_builder_completes_without_sleeping() {
        let response = leptos_axum::ResponseOptions::default();
        let mut action = Box::pin(toggle_dark_mode_with_response(Some(&response), false));
        let waker = std::task::Waker::from(Arc::new(NoopWake));
        let mut context = std::task::Context::from_waker(&waker);
        let started = std::time::Instant::now();
        let result = std::future::Future::poll(action.as_mut(), &mut context);

        assert!(matches!(result, std::task::Poll::Ready(false)));
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(
            response.0.read().unwrap().headers[SET_COOKIE]
                .to_str()
                .unwrap(),
            "darkmode=false"
        );
    }
}

#[cfg(not(feature = "ssr"))]
fn initial_prefers_dark(_cx: Scope) -> bool {
    use wasm_bindgen::JsCast;
    use web_sys::HtmlDocument;

    let window = web_sys::window().expect("no global `window` exists");
    let doc = window
        .document()
        .expect("should have a document")
        .unchecked_into::<HtmlDocument>();
    let cookie = doc.cookie().unwrap_or_default();
    cookie.contains("darkmode=true")
}

#[cfg(feature = "ssr")]
fn initial_prefers_dark(cx: Scope) -> bool {
    use hyper::header::COOKIE;
    use leptos_axum::RequestParts;

    use_context::<RequestParts>(cx)
        .and_then(|req| {
            req.headers.get(COOKIE).and_then(|cookie| {
                std::str::from_utf8(cookie.as_bytes())
                    .ok()
                    .map(|cookies| cookies.contains("darkmode=true"))
            })
        })
        .unwrap_or(true)
}

#[component]
pub fn DarkModeToggle(cx: Scope) -> impl IntoView {
    let initial = initial_prefers_dark(cx);

    let toggle_dark_mode_action = create_server_action::<ToggleDarkMode>(cx);
    // input is `Some(value)` when pending, and `None` if not pending
    let input = toggle_dark_mode_action.input();
    // value contains most recently-returned value
    let value = toggle_dark_mode_action.value();

    // NOTE: if you're following along the with video, this was implemented
    // incorrectly at the time I made it, due to a bug in <ActionForm/> that
    // was not resetting input. This is how it should have been implemented
    // all along, which would also have fixed the bug at 49:24!
    let prefers_dark = move || {
        match (input.get(), value.get()) {
            // if there's some current input, use that optimistically
            (Some(submission), _) => submission.prefers_dark,
            // otherwise, if there was a previous value confirmed by server, use that
            (_, Some(Ok(value))) => value,
            // otherwise, use the initial value
            _ => initial,
        }
    };

    let color_scheme = move || {
        if prefers_dark() {
            "dark".to_string()
        } else {
            "light".to_string()
        }
    };

    view! { cx,
        <Meta
            name="color-scheme"
            content=color_scheme
        />
        <ActionForm action=toggle_dark_mode_action>
            <input
                type="hidden"
                name="prefers_dark"
                value=move || (!prefers_dark()).to_string()
            />
            <input
                type="submit"
                value=move || {
                    if prefers_dark() {
                        "Switch to Light Mode"
                    } else {
                        "Switch to Dark Mode"
                    }
                }
            />
        </ActionForm>
    }
}
