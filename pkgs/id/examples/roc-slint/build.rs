//! Compiles `ui/study.slint` for the native Slint host driving the Study Cards
//! Wasm guest on the 14-export wasm32 `web_*` ABI (`../roc-web-wasm/ABI.md`,
//! `web_abi_version() -> 1`; distinct from `../roc-world/ABI.md`).
fn main() {
    slint_build::compile("ui/study.slint").expect("compile the Study Cards Slint view");
}
