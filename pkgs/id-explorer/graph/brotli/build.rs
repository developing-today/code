fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("TARGET").as_deref() == Ok("wasm32-unknown-unknown") {
        // Constrain the decoder's working set, including the history
        // window and internal allocations, independently of the payload.
        println!("cargo:rustc-link-arg=--max-memory=134217728");
    }
}
