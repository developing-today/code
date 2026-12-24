pub use web_gen_api_app as app;

cfg_select! {
    feature = "hydrate" => {

  use wasm_bindgen::prelude::wasm_bindgen;

    #[wasm_bindgen]
    pub fn hydrate() {
      use app::*;
      use leptos::*;

      console_error_panic_hook::set_once();

      leptos::mount::hydrate_body(move || {
          view! { <App/> }
      });
    }
    }
    _ => {}
}
