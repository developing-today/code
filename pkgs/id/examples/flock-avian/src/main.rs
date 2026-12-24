//! ABI boundary: native CLI entry point invoking `id_flock_avian::verify()` (./lib.rs);
//! executes pure-Rust Avian physics replay without directly invoking Wasm guest exports
//! from ../../roc-world/ABI.md (`plaza_*`, v1) or ../../roc-web-wasm/ABI.md (`web_*`, v1).
fn main() {
    id_flock_avian::verify();
}
