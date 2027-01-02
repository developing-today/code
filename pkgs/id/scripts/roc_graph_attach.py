#!/usr/bin/env python3
"""Attach repo-generated Roc apps into the ID provenance graph.

Scans `<apps-dir>/*/app.toml`, optional built `<app>-web.wasm`, provenance
receipts (`provenance.json`, schema 1/2/3), and CycloneDX SBOMs (`*.cdx.json`),
and emits:
  1. Deterministic `id graph` operations JSON (`{ "operations": [...] }`) with
     `manifest-for`, `built-from`, `sbom-for`, `attests`, and `published-as`
     link edges matching `pkgs/id/scripts/graph/README.md`.
  2. A catalog provenance summary JSON (`packaged-provenance.json`) keyed by
     app ID with `provenanceGraphId`, `sbomSha256`, `buildSha256`, and optional
     `attestationDigest`, unified with dynamic Store publishes.
  3. Optionally signs `id.roc.build/v1` records with Ed25519 when
     `--ed25519-key-file` is supplied (private key bytes are never printed or
     recorded).

Non-wasm apps are handled cleanly by recording `wasm: null` while still
emitting their `app.toml`, source, SBOM, and provenance receipt nodes.

Operator script argument contract (#3352): every argument is declared and
parsed strictly with `allow_abbrev=False` before reading files or writing
outputs; unaccounted or malformed options exit with status 2.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

from roc_wasm_provenance import read_receipt

APP_ID_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def canonical_json_bytes(obj: object) -> bytes:
    return (json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False) + "\n").encode("utf-8")


def deterministic_graph_id(app_id: str, digests: dict[str, str | None]) -> str:
    """Compute a stable, deterministic provenance graph ID for a repo-generated Roc app."""
    payload = canonical_json_bytes({"namespace": "roc-app", "name": app_id, "digests": digests})
    return f"content/raw-blake3-256.{sha256_bytes(payload)}"


def sign_ed25519(payload: bytes, key_file: Path) -> dict[str, str]:
    """Sign canonical JSON bytes with an Ed25519 private key file (PEM) without leaking the key."""
    if key_file.is_symlink() or not key_file.is_file():
        raise ValueError("Ed25519 key file must be a regular file")
    import base64
    import tempfile

    with tempfile.TemporaryDirectory() as tmp:
        in_path = Path(tmp) / "record.json"
        sig_path = Path(tmp) / "record.sig"
        in_path.write_bytes(payload)
        proc = subprocess.run(
            ["openssl", "pkeyutl", "-sign", "-inkey", str(key_file), "-rawin",
             "-in", str(in_path), "-out", str(sig_path)],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != 0:
            raise ValueError(f"Ed25519 signing failed: {proc.stderr.strip() or proc.stdout.strip()}")
        sig_b64 = base64.b64encode(sig_path.read_bytes()).decode("ascii")
    return {
        "algorithm": "Ed25519",
        "keyRef": key_file.name,
        "signature": sig_b64,
    }


def build_synthetic_sbom(app_id: str, version: str, manifest_sha: str,
                         source_info: dict[str, str] | None,
                         wasm_info: dict[str, object] | None,
                         compiler_pin: str | None) -> dict[str, object]:
    components: list[dict[str, object]] = [
        {
            "type": "file",
            "bom-ref": f"manifest:{app_id}/app.toml",
            "name": f"{app_id}/app.toml",
            "hashes": [{"alg": "SHA-256", "content": manifest_sha}],
        }
    ]
    if source_info is not None:
        components.append({
            "type": "file",
            "bom-ref": f"source:{source_info['name']}",
            "name": source_info["name"],
            "hashes": [{"alg": "SHA-256", "content": source_info["sha256"]}],
        })
    if wasm_info is not None:
        components.append({
            "type": "file",
            "bom-ref": f"wasm:{wasm_info['name']}",
            "name": wasm_info["name"],
            "hashes": [{"alg": "SHA-256", "content": wasm_info["sha256"]}],
        })
    props = [{"name": "roc:origin", "value": "repo-generated"}]
    if compiler_pin:
        props.append({"name": "roc:compiler:version", "value": compiler_pin})
    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": app_id,
                "version": version,
                "properties": props,
            }
        },
        "components": components,
    }


def scan_app(app_dir: Path, wasm_dir: Path | None, sbom_dir: Path | None,
             compiler_pin: str | None, key_file: Path | None,
             attestation_digest: str | None = None,
             timestamp: str | None = None,
             receipt_dir: Path | None = None,
             sbom_collector: dict[str, bytes] | None = None) -> tuple[list[dict[str, object]], dict[str, object]]:
    manifest_path = app_dir / "app.toml"
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    app = manifest.get("app", {})
    app_id = str(app.get("id") or app_dir.name)
    if not APP_ID_RE.fullmatch(app_id):
        raise ValueError(f"invalid app ID {app_id!r} in {manifest_path}")
    version = str(app.get("version") or "0.0.0")
    manifest_sha = sha256_file(manifest_path)
    manifest_size = manifest_path.stat().st_size

    # Source entry (prefer web/main.roc, fallback to program/main.roc)
    source_path: Path | None = None
    for candidate in (app_dir / "web/main.roc", app_dir / "program/main.roc"):
        if candidate.is_file() and not candidate.is_symlink():
            source_path = candidate
            break
    source_info: dict[str, str] | None = None
    if source_path is not None:
        source_info = {
            "name": source_path.relative_to(app_dir).as_posix(),
            "sha256": sha256_file(source_path),
            "size": str(source_path.stat().st_size),
        }

    # Built Wasm (optional — non-wasm apps cleanly record wasm: null)
    wasm_path: Path | None = None
    wasm_candidates = []
    if wasm_dir is not None:
        wasm_candidates.append(wasm_dir / f"{app_id}-web.wasm")
    wasm_candidates.append(app_dir / "web" / f"{app_id}-web.wasm")
    for candidate in wasm_candidates:
        if candidate.is_file() and not candidate.is_symlink():
            wasm_path = candidate
            break
    wasm_info: dict[str, object] | None = None
    if wasm_path is not None:
        wasm_info = {
            "name": wasm_path.name,
            "sha256": sha256_file(wasm_path),
            "size": wasm_path.stat().st_size,
        }

    # Optional pre-existing provenance receipt
    receipt_data: dict[str, object] | None = None
    candidates = [app_dir / "web/provenance.json", app_dir / "provenance.json"]
    staged_receipt = None if receipt_dir is None else receipt_dir / f"{app_id}-web.provenance.json"
    if staged_receipt is not None:
        candidates.append(staged_receipt)
    present = [path for path in candidates if path.exists() or path.is_symlink()]
    if len(present) > 1:
        raise ValueError(f"{app_id}: ambiguous provenance receipts")
    if present:
        receipt_path = present[0]
        if receipt_path.is_symlink() or not receipt_path.is_file():
            raise ValueError(f"{app_id}: provenance receipt must be a regular file")
        # A receipt is evidence only for the selected release bytes, not
        # for a different local build. Reuse the schema validator, then
        # bind the source and final artifact to this scan before attesting.
        receipt_data = read_receipt(receipt_path)
        if receipt_path == staged_receipt:
            if wasm_dir is None or wasm_path != wasm_dir / f"{app_id}-web.wasm":
                raise ValueError(f"{app_id}: staged provenance needs selected staged Wasm")
            if receipt_data["schema"] < 2:
                raise ValueError(f"{app_id}: staged provenance needs a source-bound receipt")
        if wasm_info is None or receipt_data["artifact"]["sha256"] != wasm_info["sha256"]:
            raise ValueError(f"{app_id}: provenance receipt does not match selected Wasm")
        compiler = receipt_data["compiler"]
        if compiler_pin is not None and compiler["version"] != compiler_pin:
            raise ValueError(f"{app_id}: provenance compiler version does not match pin")
        if "source" in receipt_data:
            recorded_source = receipt_data["source"]
            if (source_path is None or source_info is None
                    or recorded_source["name"] != source_path.name
                    or recorded_source["sha256"] != source_info["sha256"]):
                raise ValueError(f"{app_id}: provenance receipt does not match source entry")

    # SBOM (read existing .cdx.json if present, else generate deterministic CycloneDX 1.5)
    sbom_path: Path | None = None
    if sbom_dir is not None:
        candidate = sbom_dir / f"{app_id}.cdx.json"
        if candidate.is_file() and not candidate.is_symlink():
            sbom_path = candidate
    if sbom_path is not None:
        sbom_bytes = sbom_path.read_bytes()
    else:
        sbom_obj = build_synthetic_sbom(app_id, version, manifest_sha, source_info, wasm_info, compiler_pin)
        sbom_bytes = canonical_json_bytes(sbom_obj)
    sbom_sha = sha256_bytes(sbom_bytes)
    if sbom_collector is not None:
        sbom_collector[app_id] = sbom_bytes

    # id.roc.build/v1 record (unified with dynamic Store builds)
    build_record: dict[str, object] = {
        "schema": "id.roc.build/v1",
        "origin": "repo-generated",
        "app": app_id,
        "version": version,
        "manifest": {"name": "app.toml", "sha256": manifest_sha},
        "source": source_info,
        "wasm": wasm_info,
        "sbom": {"name": f"{app_id}.cdx.json", "sha256": sbom_sha, "format": "cyclonedx-json"},
        "compiler": compiler_pin,
        "receiptSchema": receipt_data.get("schema") if isinstance(receipt_data, dict) else None,
        "at": timestamp or _default_timestamp(),
    }
    if receipt_data is not None:
        # This is an observed compiler entrypoint digest from the receipt,
        # not an independent compiler signature or reproducibility proof.
        build_record["receiptCompilerVersion"] = receipt_data["compiler"]["version"]
        build_record["compilerEntrypointSha256"] = receipt_data["compiler"]["entrypoint_sha256"]
    if receipt_data is not None and "raw_artifact" in receipt_data:
        build_record["rawArtifact"] = receipt_data["raw_artifact"]
    if receipt_data is not None and "post_process" in receipt_data:
        build_record["postProcess"] = receipt_data["post_process"]
    record_bytes = canonical_json_bytes(build_record)
    if key_file is not None:
        build_record["signature"] = sign_ed25519(record_bytes, key_file)
        record_bytes = canonical_json_bytes(build_record)
    build_sha = sha256_bytes(record_bytes)

    digests = {
        "manifest": manifest_sha,
        "source": source_info["sha256"] if source_info else None,
        "wasm": str(wasm_info["sha256"]) if wasm_info else None,
        "sbom": sbom_sha,
        "build": build_sha,
    }
    graph_id = deterministic_graph_id(app_id, digests)

    # Build deterministic id graph operations (matches pkgs/id/scripts/graph/README.md)
    ops: list[dict[str, object]] = []
    # 0: canonical app node
    app_idx = len(ops)
    ops.append({"op": "node", "namespace": "roc-app", "name": app_id})

    # 1: manifest ref
    manifest_idx = len(ops)
    ops.append({
        "op": "ref",
        "hash": manifest_sha,
        "size": manifest_size,
        "label": f"{app_id}/app.toml",
        "format": "text",
    })
    ops.append({"op": "link", "from": f"${manifest_idx}", "relation": "manifest-for", "to": f"${app_idx}"})

    # 2: target subject (wasm ref if present, otherwise app node)
    subject_idx = app_idx
    if wasm_info is not None:
        wasm_idx = len(ops)
        ops.append({
            "op": "ref",
            "hash": str(wasm_info["sha256"]),
            "size": int(wasm_info["size"]),
            "label": str(wasm_info["name"]),
            "format": "bytes",
        })
        subject_idx = wasm_idx
        ops.append({"op": "link", "from": f"${manifest_idx}", "relation": "manifest-for", "to": f"${wasm_idx}"})

    # 3: source ref + built-from link
    if source_info is not None:
        source_idx = len(ops)
        ops.append({
            "op": "ref",
            "hash": source_info["sha256"],
            "size": int(source_info["size"]),
            "label": f"{app_id}/{source_info['name']}",
            "format": "text",
        })
        ops.append({"op": "link", "from": f"${subject_idx}", "relation": "built-from", "to": f"${source_idx}"})
    else:
        ops.append({"op": "link", "from": f"${subject_idx}", "relation": "built-from", "to": f"${manifest_idx}"})

    # 4: SBOM ref + sbom-for link
    sbom_idx = len(ops)
    ops.append({
        "op": "ref",
        "hash": sbom_sha,
        "size": len(sbom_bytes),
        "label": f"{app_id}.cdx.json",
        "format": "json",
    })
    ops.append({"op": "link", "from": f"${sbom_idx}", "relation": "sbom-for", "to": f"${subject_idx}"})

    # 5: build receipt ref + attests link
    receipt_idx = len(ops)
    ops.append({
        "op": "ref",
        "hash": build_sha,
        "size": len(record_bytes),
        "label": f"{app_id}.id.roc.build.v1.json",
        "format": "json",
    })
    ops.append({"op": "link", "from": f"${receipt_idx}", "relation": "attests", "to": f"${subject_idx}"})

    # 6: published-as link connecting catalog entry node to subject
    ops.append({"op": "link", "from": f"${app_idx}", "relation": "published-as", "to": f"${subject_idx}"})

    entry: dict[str, object] = {
        "id": app_id,
        "version": version,
        "origin": "repo-generated",
        "wasm": wasm_info,
        "provenanceGraphId": graph_id,
        "sbomSha256": sbom_sha,
        "buildSha256": build_sha,
        "attestationDigest": attestation_digest,
        "record": build_record,
    }
    return ops, entry


def _default_timestamp() -> str:
    raw_epoch = os.environ.get("SOURCE_DATE_EPOCH")
    if raw_epoch is not None and raw_epoch.strip() != "":
        epoch = int(raw_epoch.strip())
        return datetime.fromtimestamp(epoch, tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def nonempty_path(raw: str) -> Path:
    if not raw or not raw.strip() or "\x00" in raw:
        raise argparse.ArgumentTypeError("path must not be empty")
    return Path(raw)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--apps-dir", type=nonempty_path, required=True,
                        help="Directory containing Roc app subdirectories with app.toml")
    parser.add_argument("--wasm-dir", type=nonempty_path, default=None,
                        help="Optional directory holding built <app>-web.wasm modules")
    parser.add_argument("--receipt-dir", type=nonempty_path, default=None,
                        help="Optional dedicated directory of producer <app>-web.provenance.json receipts (requires --wasm-dir)")
    parser.add_argument("--sbom-dir", type=nonempty_path, default=None,
                        help="Optional directory holding pre-generated <app>.cdx.json SBOMs")
    parser.add_argument("--out-ops", type=nonempty_path, required=True,
                        help="Output path for deterministic id graph operations JSON")
    parser.add_argument("--out-catalog", type=nonempty_path, required=True,
                        help="Output path for packaged-provenance.json catalog summary")
    parser.add_argument("--out-sbom-dir", type=nonempty_path, default=None,
                        help="Optional output directory where per-app <app_id>.cdx.json SBOMs are written")
    parser.add_argument("--compiler-pin", default=None,
                        help="Optional Roc compiler version pin (defaults to pkgs/id/nix/roc-version)")
    parser.add_argument("--ed25519-key-file", type=nonempty_path, default=None,
                        help="Optional Ed25519 PEM private key file to sign id.roc.build/v1 records")
    parser.add_argument("--attestation-digest", default=None,
                        help="Optional GitHub attestation digest (sha256:...) to record on catalog entries")
    parser.add_argument("--timestamp", default=None,
                        help="Optional ISO-8601 UTC timestamp for deterministic output (defaults to SOURCE_DATE_EPOCH or now)")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    try:
        if not args.apps_dir.is_dir():
            raise ValueError(f"--apps-dir is not a directory: {args.apps_dir}")
        staged_ids: set[str] = set()
        if args.receipt_dir is not None:
            if (args.wasm_dir is None or args.wasm_dir.is_symlink()
                    or not args.wasm_dir.is_dir()):
                raise ValueError("--receipt-dir requires a regular --wasm-dir directory")
            if args.receipt_dir.is_symlink() or not args.receipt_dir.is_dir():
                raise ValueError("--receipt-dir must be a regular directory")
            suffix = "-web.provenance.json"
            for path in args.receipt_dir.iterdir():
                app_id = path.name.removesuffix(suffix)
                if (not path.name.endswith(suffix) or not APP_ID_RE.fullmatch(app_id)
                        or path.is_symlink() or not path.is_file()):
                    raise ValueError(f"invalid staged provenance entry: {path.name}")
                staged_ids.add(app_id)

        compiler_pin = args.compiler_pin
        if compiler_pin is None:
            pin_file = Path(__file__).resolve().parents[1] / "nix/roc-version"
            if pin_file.is_file():
                compiler_pin = pin_file.read_text(encoding="utf-8").strip()

        resolved_timestamp = args.timestamp or _default_timestamp()
        all_ops: list[dict[str, object]] = []
        catalog_entries: dict[str, dict[str, object]] = {}
        sbom_outputs: dict[str, bytes] = {}
        app_dirs = sorted(
            p for p in args.apps_dir.iterdir()
            if p.is_dir() and not p.is_symlink() and (p / "app.toml").is_file()
        )
        for app_dir in app_dirs:
            app_ops, entry = scan_app(
                app_dir,
                wasm_dir=args.wasm_dir,
                sbom_dir=args.sbom_dir,
                compiler_pin=compiler_pin,
                key_file=args.ed25519_key_file,
                attestation_digest=args.attestation_digest,
                timestamp=resolved_timestamp,
                receipt_dir=args.receipt_dir,
                sbom_collector=sbom_outputs if args.out_sbom_dir is not None else None,
            )
            # Re-base $N local op references cleanly for combined envelope
            offset = len(all_ops)
            for op in app_ops:
                rebased = dict(op)
                for field in ("from", "to", "subject"):
                    val = rebased.get(field)
                    if isinstance(val, str) and val.startswith("$") and val[1:].isdigit():
                        rebased[field] = f"${int(val[1:]) + offset}"
                all_ops.append(rebased)
            app_id = str(entry["id"])
            if app_id in catalog_entries:
                raise ValueError(f"duplicate app identity: {app_id}")
            catalog_entries[app_id] = entry

        unknown = staged_ids - catalog_entries.keys()
        if unknown:
            raise ValueError(f"staged provenance for unknown apps: {sorted(unknown)}")
        if args.out_sbom_dir is not None:
            if args.out_sbom_dir.is_symlink():
                raise ValueError(f"--out-sbom-dir must not be a symlink: {args.out_sbom_dir}")
            args.out_sbom_dir.mkdir(parents=True, exist_ok=True)
            for app_id, sbom_bytes in sorted(sbom_outputs.items()):
                (args.out_sbom_dir / f"{app_id}.cdx.json").write_bytes(sbom_bytes)
        args.out_ops.parent.mkdir(parents=True, exist_ok=True)
        args.out_ops.write_text(
            json.dumps({"schema": "id.roc.graph-ops/v1", "operations": all_ops}, indent=2, sort_keys=True) + "\n",
            encoding="utf-8",
        )
        args.out_catalog.parent.mkdir(parents=True, exist_ok=True)
        args.out_catalog.write_text(
            json.dumps({
                "schema": "id.roc.packaged-provenance/v1",
                "count": len(catalog_entries),
                "apps": catalog_entries,
            }, indent=2, sort_keys=True) + "\n",
            encoding="utf-8",
        )
        wasm_count = sum(1 for e in catalog_entries.values() if e["wasm"] is not None)
        print(f"Attached {len(catalog_entries)} Roc app(s) ({wasm_count} with Wasm) -> {args.out_ops}")
        return 0
    except (OSError, ValueError, tomllib.TOMLDecodeError, subprocess.SubprocessError) as exc:
        print(f"roc_graph_attach: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
