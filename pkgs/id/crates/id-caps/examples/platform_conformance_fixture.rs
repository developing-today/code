//! Print one shipped ID conformance declaration fixture as a JSON report.
//! Run on a verification runner with fixture name `gemini` or `roc-world`.
//! This neither inspects nor certifies a live host.

use std::error::Error;

use id_caps::conformance_kit::run_core_conformance_kit;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    gemini_platform_declaration, roc_world_platform_declaration,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use serde_json::json;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let choice = args.next().ok_or("Usage: platform_conformance_fixture gemini|roc-world")?;
    if args.next().is_some() {
        return Err("Usage: platform_conformance_fixture gemini|roc-world".into());
    }
    let identity = ProviderIdentity([7; 32]);
    let declaration = match choice.as_str() {
        "gemini" => gemini_platform_declaration(identity, 1, 1_700_000_000),
        "roc-world" => roc_world_platform_declaration(identity, 1, 1_700_000_000),
        _ => return Err("Unknown fixture; choose gemini or roc-world".into()),
    };
    let report = run_core_conformance_kit(&declaration, &PROVIDER_REGISTRY);
    let passed = report.all_passed();
    println!("{}", serde_json::to_string_pretty(&json!({
        "scope": "shipped_declaration_fixture_only",
        "fixture": choice,
        "live_host_certified": false,
        "report": report,
    }))?);
    if !passed {
        return Err("Fixture conformance checks failed".into());
    }
    Ok(())
}
