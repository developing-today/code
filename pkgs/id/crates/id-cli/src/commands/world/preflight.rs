//! Offline preflight parity preview. This command does not join a world.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use id_caps::session_synth::{
    BuiltinSurface, MAX_PREFLIGHT_MANIFEST_BYTES, WorldPreflightManifest,
    cli_terminal_platform_declaration, default_surface_identity,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

pub(super) fn inspect_manifest(path: &Path) -> Result<String> {
    let mut bytes = Vec::new();
    File::open(path)
        .with_context(|| format!("open preflight manifest {}", path.display()))?
        .take(MAX_PREFLIGHT_MANIFEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .context("read preflight manifest")?;
    ensure!(
        bytes.len() <= MAX_PREFLIGHT_MANIFEST_BYTES,
        "preflight manifest exceeds {MAX_PREFLIGHT_MANIFEST_BYTES} bytes"
    );
    let text = std::str::from_utf8(&bytes).context("read preflight manifest as UTF-8")?;
    let manifest = WorldPreflightManifest::from_canonical_json(text, &PROVIDER_REGISTRY)
        .context("verify local preflight manifest integrity")?;
    let decl = cli_terminal_platform_declaration(
        default_surface_identity(BuiltinSurface::CliTerminal),
        1,
        0,
    );
    let offered = decl.offered_capabilities.into_iter().collect();
    let mut report = String::from(
        "Offline parity preview (no live host, release trust, or admission check)\n",
    );
    report.push_str(
        &manifest.render_parity_card(super::join::CLI_PREFLIGHT_SURFACE, &offered),
    );
    Ok(report)
}
