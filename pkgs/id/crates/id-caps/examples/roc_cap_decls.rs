//! Emit closed Roc declarations from a local capability requirements file.
//! Run: cargo run --locked -p id-caps --example roc_cap_decls -- --pair unscoped_impure REQ.toml
//! The explicit purity is a code generation bound, not an authorization grant.
use std::{
    env,
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
use id_caps::{
    cap_expr::parse_requirements_toml,
    roc_cap_req::{compose_capability_declarations, generate_cap_req},
    world_caps::PurityLevel,
};

const LIMIT: usize = 64 * 1024;
const USAGE: &str = "usage: roc_cap_decls (--requests | --pair) PURITY REQUIREMENTS.toml";

fn emit(source: &str, raw_purity: &str, pair: bool) -> Result<String> {
    ensure!(
        source.len() <= LIMIT,
        "requirements must not exceed {LIMIT} bytes"
    );
    let purity = PurityLevel::from_wire_name(raw_purity).context("unknown purity level")?;
    let doc = parse_requirements_toml(source).context("invalid capability requirements")?;
    if pair {
        let Some(declarations) = compose_capability_declarations(&doc, purity)? else {
            return Ok(String::new());
        };
        return Ok(format!(
            "{}\n{}",
            declarations.cap_req, declarations.cap_result
        ));
    }
    generate_cap_req(&doc, purity)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).take(4).collect();
    let [mode, purity, path] = args.as_slice() else {
        bail!("{USAGE}")
    };
    let pair = match mode.to_str() {
        Some("--pair") => true,
        Some("--requests") => false,
        _ => bail!("{USAGE}"),
    };
    let path = Path::new(path);
    ensure!(
        path.symlink_metadata()?.file_type().is_file(),
        "requirements must be a regular local file"
    );
    let mut input = Vec::new();
    File::open(path)?
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut input)?;
    ensure!(
        input.len() <= LIMIT,
        "requirements must not exceed {LIMIT} bytes"
    );
    let declarations = emit(
        std::str::from_utf8(&input)?,
        purity.to_str().context(USAGE)?,
        pair,
    )?;
    // Do not start stdout until both requested sections have been generated.
    io::stdout().lock().write_all(declarations.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_is_stable_for_the_same_provider_set() {
        let a = "schema_version = 1\nrequired = { op = 'all_of', items = [{cap = 'time.now'}, {cap = 'random.u64'}] }";
        let b = "schema_version = 1\nrequired = { op = 'all_of', items = [{cap = 'random.u64'}, {cap = 'time.now'}] }";
        let generated = emit(a, "unscoped_impure", true).unwrap();
        assert_eq!(generated, emit(b, "unscoped_impure", true).unwrap());
        assert!(generated.contains("CapReq :="));
        assert!(generated.contains("CapResult :="));
        assert!(generated.contains("Refused({ code : Str })"));
    }

    #[test]
    fn unavailable_result_schema_does_not_emit_a_pair() {
        let http = "schema_version = 1\nrequired = { cap = 'http.fetch' }";
        assert!(
            emit(http, "unscoped_impure", false)
                .unwrap()
                .contains("CapReq :=")
        );
        assert!(emit(http, "unscoped_impure", true).is_err());
        assert!(emit(http, "pure", false).is_err());
        assert!(emit(http, "unknown", false).is_err());
        assert!(emit(&" ".repeat(LIMIT + 1), "unscoped_impure", false).is_err());
    }

    #[test]
    fn pure_profile_emits_no_capability_declarations() {
        // Oracle: the existing platform-pure contract exposes neither RocCap nor wants.
        let empty = "schema_version = 1\nrequired = { op = 'all_of', items = [] }";
        assert_eq!(emit(empty, "pure", true).unwrap(), "");
    }
}
