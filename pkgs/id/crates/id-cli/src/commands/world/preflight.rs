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

pub(super) fn inspect_manifest(
    path: &Path,
    expected_digest: Option<&str>,
    json: bool,
) -> Result<String> {
    if let Some(digest) = expected_digest {
        ensure!(
            digest.len() == 64
                && digest
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "expected manifest digest must be 64 lowercase hexadecimal characters"
        );
    }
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
    if let Some(digest) = expected_digest {
        ensure!(
            manifest.manifest_digest == digest,
            "preflight manifest does not match the expected digest"
        );
    }
    let decl = cli_terminal_platform_declaration(
        default_surface_identity(BuiltinSurface::CliTerminal),
        1,
        0,
    );
    let offered = decl.offered_capabilities.into_iter().collect();
    let surface = super::join::CLI_PREFLIGHT_SURFACE;
    let card = manifest.render_parity_card(surface, &offered);
    if json {
        let report = serde_json::json!({
            "schema_version": 1,
            "world_id": manifest.world_id,
            "manifest_digest": manifest.manifest_digest,
            "surface": surface,
            "verification": "local_manifest_integrity",
            "live_checks_performed": false,
            "parity_card": card,
        });
        return Ok(format!("{report}\n"));
    }
    let mut report =
        String::from("Offline parity preview (no live host, release trust, or admission check)\n");
    report.push_str(&card);
    Ok(report)
}
