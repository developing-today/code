//! ABI boundary: native Rust CLI driver calling `id_flock_comparison::compare()`;
//! invokes no Wasm guest exports from ../../roc-world/ABI.md (`plaza_*`, v1),
//! ../../roc-web-wasm/ABI.md (`web_*`, v1), or ../../roc-stdio/platform.roc.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let report = id_flock_comparison::compare()?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
