"""Build a Roc Wasm module with an exact-compiler receipt, or check a bundle.

Receipt schema 2 (#26108) also records the source entry's name and SHA-256,
so a bundle names what was compiled, not only what compiled it. Schema 1
receipts (compiler + artifact only) remain checkable. ``check --source
ENTRY.roc`` additionally verifies that recorded source against the actual
entry file (name and digest); a schema 1 receipt has no source to verify
against, so combining it with ``--source`` fails closed.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False`` before resolving tools or
touching files; unaccounted or malformed options exit with status 2.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
from shutil import copyfile, rmtree, which
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
ARTIFACT = "module.wasm"
RECEIPT = "provenance.json"
HEX256 = re.compile(r"[0-9a-f]{64}")
MEMORY_DIGITS = re.compile(r"[1-9][0-9]{0,9}")


def digest(path):
    with path.open("rb") as stream:
        state = hashlib.sha256()
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            state.update(chunk)
        return state.hexdigest()


def executable(preference):
    command = which(preference)
    if not command:
        raise ValueError(f"Roc compiler not found: {preference}")
    file = Path(command).resolve(strict=True)
    if not file.is_file():
        raise ValueError("Roc compiler must be a regular file")
    return file


def compiler_identity(compiler, expected):
    if not expected:
        raise ValueError("the Roc compiler pin is empty")
    prior = digest(compiler)
    result = subprocess.run([str(compiler), "version"], capture_output=True,
                            text=True, timeout=15, check=False)
    if result.returncode or result.stdout.strip() != f"Roc compiler version {expected}" or result.stderr.strip():
        raise ValueError(f"Roc compiler does not match pin {expected}: "
                         f"{(result.stdout + result.stderr).strip()}")
    if digest(compiler) != prior:
        raise ValueError("Roc compiler changed while reading its version")
    return {"version": expected, "entrypoint_sha256": prior}


def artifact_identity(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError("module.wasm must be a regular file")
    with path.open("rb") as stream:
        if stream.read(8) != b"\x00asm\x01\x00\x00\x00":
            raise ValueError("module.wasm does not have a core WebAssembly v1 header")
    return {"name": ARTIFACT, "sha256": digest(path)}


def build(compiler, pin, entry, bundle, memory=None):
    entry = entry.resolve(strict=True)
    if entry.suffix != ".roc" or not entry.is_file():
        raise ValueError("entry must be a regular .roc source file")
    bundle = bundle.absolute()
    identity = compiler_identity(compiler, pin)
    source = {"name": entry.name, "sha256": digest(entry)}
    bundle.mkdir(mode=0o700)  # exclusive: never replace a prior bundle
    try:
        artifact = bundle / ARTIFACT
        args = [str(compiler), "build", entry.name, "--target=wasm32", f"--output={artifact}"]
        if memory is not None:
            args.append(f"--wasm-memory={memory}")
        subprocess.run(args, cwd=entry.parent, timeout=240, check=True)
        if digest(compiler) != identity["entrypoint_sha256"]:
            raise ValueError("Roc compiler changed during build")
        if digest(entry) != source["sha256"]:
            raise ValueError("Roc source entry changed during build")
        data = {"schema": 2, "compiler": identity, "source": source,
                "artifact": artifact_identity(artifact)}
        with (bundle / RECEIPT).open("x", encoding="utf-8") as stream:
            json.dump(data, stream, sort_keys=True, indent=2)
            stream.write("\n")
        return data
    except BaseException:
        rmtree(bundle)
        raise


def build_app(compiler, pin, web_dir, bundle):
    """Wrap a reviewed app recipe, recording its fresh final shipped bytes.

    Schema 2 here binds the configured compiler entrypoint and entry source
    to the final recipe output, not an unobserved raw compiler artifact or
    a complete source closure. Never issue a receipt for an existing output.
    """
    if web_dir.is_symlink() or not web_dir.is_dir() or web_dir.name != "web":
        raise ValueError("app web directory must be a regular web directory")
    web_dir = web_dir.resolve(strict=True)
    app_id = web_dir.parent.name
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]*", app_id):
        raise ValueError("invalid app directory name")
    entry, recipe = web_dir / "main.roc", web_dir / "build.sh"
    if any(p.is_symlink() or not p.is_file() for p in (entry, recipe)):
        raise ValueError("app recipe and source must be regular files")
    result = web_dir / f"{app_id}-web.wasm"
    if result.exists() or result.is_symlink():
        raise ValueError("existing app output: use a clean build directory")
    source = source_identity(entry)
    identity = compiler_identity(compiler, pin)
    recipe_hash = digest(recipe)
    bundle = bundle.absolute()
    bundle.mkdir(mode=0o700)
    try:
        subprocess.run(["bash", "./build.sh"], cwd=web_dir,
                       env={**os.environ, "ROC": str(compiler)},
                       timeout=3600, check=True)
        if compiler_identity(compiler, pin) != identity:
            raise ValueError("Roc compiler changed during app build")
        if (entry.is_symlink() or source_identity(entry) != source
                or recipe.is_symlink() or digest(recipe) != recipe_hash):
            raise ValueError("Roc app entry or recipe changed during build")
        shipped = artifact_identity(result)
        artifact = bundle / ARTIFACT
        copyfile(result, artifact)
        if artifact_identity(artifact) != shipped or artifact_identity(result) != shipped:
            raise ValueError("Roc app output changed during staging")
        record = {"schema": 2, "compiler": identity,
                  "source": source, "artifact": shipped}
        with (bundle / RECEIPT).open("x", encoding="utf-8") as stream:
            json.dump(record, stream, sort_keys=True, indent=2)
            stream.write("\n")
        return record
    except BaseException:
        rmtree(bundle)
        raise


def unique_fields(pairs):
    fields = {}
    for key, value in pairs:
        if key in fields:
            raise ValueError("duplicate field in Roc provenance receipt")
        fields[key] = value
    return fields


def read_receipt(bundle):
    receipt = bundle / RECEIPT if bundle.is_dir() else bundle
    if receipt.is_symlink() or not receipt.is_file() or receipt.stat().st_size > 8192:
        raise ValueError("expected a small, regular provenance.json")
    data = json.loads(receipt.read_text(encoding="utf-8"), object_pairs_hook=unique_fields)
    if not isinstance(data, dict) or type(data.get("schema")) is not int \
            or data["schema"] not in (1, 2, 3):
        raise ValueError("unsupported Roc provenance schema")
    expected = {"schema", "compiler", "artifact"}
    if data["schema"] in (2, 3):
        expected.add("source")
    if data["schema"] == 3:
        expected.update({"raw_artifact", "post_process"})
    if set(data) != expected:
        raise ValueError("unexpected fields in Roc provenance receipt")
    if data["schema"] in (2, 3):
        source = data["source"]
        if (not isinstance(source, dict) or set(source) != {"name", "sha256"}
                or not isinstance(source["sha256"], str)
                or not HEX256.fullmatch(source["sha256"])
                or not isinstance(source["name"], str)
                or not source["name"].endswith(".roc")
                or Path(source["name"]).name != source["name"]):
            raise ValueError("invalid source receipt")
    if data["schema"] == 3:
        raw_art = data["raw_artifact"]
        if (not isinstance(raw_art, dict) or set(raw_art) != {"name", "sha256"}
                or not isinstance(raw_art["sha256"], str)
                or not HEX256.fullmatch(raw_art["sha256"])
                or not isinstance(raw_art["name"], str)
                or not raw_art["name"].strip()
                or Path(raw_art["name"]).name != raw_art["name"]):
            raise ValueError("invalid raw_artifact receipt")
        pp = data["post_process"]
        if (not isinstance(pp, dict) or set(pp) != {"tool", "version", "flags"}
                or not isinstance(pp["tool"], str) or not pp["tool"].strip()
                or not isinstance(pp["version"], str) or not pp["version"].strip()
                or not isinstance(pp["flags"], list)
                or not all(isinstance(f, str) for f in pp["flags"])):
            raise ValueError("invalid post_process receipt")
    for field, extra, hash_field in [("compiler", "version", "entrypoint_sha256"),
                                     ("artifact", "name", "sha256")]:
        piece = data.get(field)
        if (not isinstance(piece, dict) or set(piece) != {hash_field, extra}
                or not isinstance(piece[hash_field], str) or not HEX256.fullmatch(piece[hash_field])):
            raise ValueError(f"invalid {field} receipt")
    version = data["compiler"]["version"]
    if not isinstance(version, str) or not version.strip() or version.strip() != version:
        raise ValueError("invalid compiler version in Roc provenance receipt")
    if data["artifact"]["name"] != ARTIFACT:
        raise ValueError("invalid Wasm artifact name in Roc provenance receipt")
    return data


def source_identity(entry):
    if entry.suffix != ".roc" or not entry.is_file():
        raise ValueError("source entry must be a regular .roc source file")
    return {"name": entry.name, "sha256": digest(entry)}


def bind_post_process(bundle, shipped_path, tool_name, tool_version, flags=None):
    """Upgrade a schema-2 bundle receipt to schema 3 binding raw and post-processed Wasm digests."""
    prior = read_receipt(bundle)
    if prior["schema"] != 2:
        raise ValueError("bind-post-process requires a schema 2 receipt")
    if not tool_name or not tool_name.strip():
        raise ValueError("post-process tool name must not be empty")
    if not tool_version or not tool_version.strip():
        raise ValueError("post-process tool version must not be empty")
    shipped = shipped_path.resolve(strict=True)
    shipped_id = artifact_identity(shipped)
    target = bundle / ARTIFACT
    if shipped != target.resolve(strict=False):
        target.write_bytes(shipped.read_bytes())
    data = {
        "schema": 3,
        "compiler": prior["compiler"],
        "source": prior["source"],
        "raw_artifact": prior["artifact"],
        "post_process": {
            "tool": tool_name.strip(),
            "version": tool_version.strip(),
            "flags": list(flags or []),
        },
        "artifact": shipped_id,
    }
    receipt_path = bundle / RECEIPT
    receipt_path.write_text(json.dumps(data, sort_keys=True, indent=2) + "\n", encoding="utf-8")
    return data


def emit_sbom(receipt_or_bundle, out_path, app_name=None, app_version=None,
              platform=None, packages_dir=None):
    """Emit a deterministic pure-stdlib CycloneDX 1.5 JSON SBOM from a schema 1/2/3 receipt."""
    data = read_receipt(receipt_or_bundle)
    name = (app_name or (data["source"]["name"] if "source" in data else ARTIFACT)).strip()
    version = (app_version or data["compiler"]["version"]).strip()
    props = [
        {"name": "roc:provenance:schema", "value": str(data["schema"])},
        {"name": "roc:compiler:version", "value": data["compiler"]["version"]},
        {"name": "roc:compiler:entrypoint_sha256", "value": data["compiler"]["entrypoint_sha256"]},
    ]
    if "raw_artifact" in data:
        props.append({"name": "roc:raw_artifact:name", "value": data["raw_artifact"]["name"]})
        props.append({"name": "roc:raw_artifact:sha256", "value": data["raw_artifact"]["sha256"]})
    if "post_process" in data:
        pp = data["post_process"]
        props.append({"name": "roc:post_process:tool", "value": pp["tool"]})
        props.append({"name": "roc:post_process:version", "value": pp["version"]})
        if pp["flags"]:
            props.append({"name": "roc:post_process:flags", "value": " ".join(pp["flags"])})
    if platform:
        props.append({"name": "roc:platform", "value": platform})

    components = [
        {
            "type": "application",
            "bom-ref": f"compiler:roc@{data['compiler']['version']}",
            "name": "roc",
            "version": data["compiler"]["version"],
            "hashes": [{"alg": "SHA-256", "content": data["compiler"]["entrypoint_sha256"]}],
        },
        {
            "type": "file",
            "bom-ref": f"artifact:{data['artifact']['name']}",
            "name": data["artifact"]["name"],
            "version": version,
            "hashes": [{"alg": "SHA-256", "content": data["artifact"]["sha256"]}],
        },
    ]
    if "source" in data:
        components.append({
            "type": "file",
            "bom-ref": f"source:{data['source']['name']}",
            "name": data["source"]["name"],
            "hashes": [{"alg": "SHA-256", "content": data["source"]["sha256"]}],
        })
    if packages_dir is not None and packages_dir.is_dir():
        for pkg_file in sorted(packages_dir.rglob("*.roc")):
            if pkg_file.is_symlink() or not pkg_file.is_file():
                continue
            rel = pkg_file.relative_to(packages_dir).as_posix()
            components.append({
                "type": "library",
                "bom-ref": f"roc-pkg:{rel}",
                "name": rel,
                "hashes": [{"alg": "SHA-256", "content": digest(pkg_file)}],
            })

    sbom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": name,
                "version": version,
                "hashes": [{"alg": "SHA-256", "content": data["artifact"]["sha256"]}],
                "properties": props,
            }
        },
        "components": components,
    }
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(sbom, sort_keys=True, indent=2) + "\n", encoding="utf-8")
    return sbom


def check(compiler, pin, bundle, source=None):
    data = read_receipt(bundle)
    if source is not None:
        if data["schema"] not in (2, 3):
            raise ValueError("receipt schema 1 does not record a source entry; "
                             "cannot verify --source")
        if source_identity(source) != data["source"]:
            raise ValueError("source entry name or SHA-256 differs from receipt")
    if data["compiler"]["version"] != pin:
        raise ValueError("Roc compiler version in receipt differs from pin")
    if data["compiler"] != compiler_identity(compiler, pin):
        raise ValueError("Roc compiler version or entrypoint SHA-256 differs from receipt")
    if data["artifact"] != artifact_identity(bundle / ARTIFACT):
        raise ValueError("Wasm artifact SHA-256 or name differs from receipt")
    return data


def memory_value(text):
    if not MEMORY_DIGITS.fullmatch(text):
        raise argparse.ArgumentTypeError("Wasm memory must be in 1..4294967296 bytes")
    value = int(text)
    if not 0 < value <= 4 * 1024 ** 3:
        raise argparse.ArgumentTypeError("Wasm memory must be in 1..4294967296 bytes")
    return value


def nonempty_path(raw):
    if not raw or not raw.strip() or "\x00" in raw:
        raise argparse.ArgumentTypeError("path must not be empty")
    return Path(raw)


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--roc", default=os.environ.get("ROC", "roc"))
    actions = parser.add_subparsers(dest="action", required=True)
    compile_app = actions.add_parser("build", allow_abbrev=False)
    compile_app.add_argument("entry", type=nonempty_path)
    compile_app.add_argument("bundle", type=nonempty_path, help="new directory for module and receipt")
    compile_app.add_argument("--wasm-memory", type=memory_value)
    app_build = actions.add_parser("build-app", allow_abbrev=False)
    app_build.add_argument("web_dir", type=nonempty_path, help="clean reviewed app web/ directory")
    app_build.add_argument("bundle", type=nonempty_path, help="new directory for final module and receipt")
    verify = actions.add_parser("check", allow_abbrev=False)
    verify.add_argument("bundle", type=nonempty_path)
    verify.add_argument("--source", type=nonempty_path,
                        help="also verify the receipt's source entry against this .roc file")
    verify.add_argument("--json", action="store_true", help="emit the verified receipt as JSON")
    bind_pp = actions.add_parser("bind-post-process", allow_abbrev=False)
    bind_pp.add_argument("bundle", type=nonempty_path)
    bind_pp.add_argument("--shipped", type=nonempty_path, required=True)
    bind_pp.add_argument("--tool", required=True)
    bind_pp.add_argument("--tool-version", required=True)
    bind_pp.add_argument("--flag", action="append", default=[])
    sbom_cmd = actions.add_parser("emit-sbom", allow_abbrev=False)
    sbom_cmd.add_argument("receipt_or_bundle", type=nonempty_path)
    sbom_cmd.add_argument("--out", type=nonempty_path, required=True)
    sbom_cmd.add_argument("--app-name", default=None)
    sbom_cmd.add_argument("--app-version", default=None)
    sbom_cmd.add_argument("--platform", default=None)
    sbom_cmd.add_argument("--packages-dir", type=nonempty_path, default=None)
    args = parser.parse_args(argv)
    if not args.roc.strip() or "\x00" in args.roc:
        parser.error("--roc must be a non-empty executable name or path")
    return args


def main(argv=None):
    args = parse_args(argv)
    try:
        if args.action == "emit-sbom":
            emit_sbom(
                args.receipt_or_bundle,
                args.out,
                app_name=args.app_name,
                app_version=args.app_version,
                platform=args.platform,
                packages_dir=args.packages_dir,
            )
            print(f"Wrote CycloneDX 1.5 SBOM to {args.out}")
            return 0
        if args.action == "bind-post-process":
            bind_post_process(
                args.bundle,
                args.shipped,
                args.tool,
                args.tool_version,
                flags=args.flag,
            )
            print(f"Updated {args.bundle / RECEIPT} to schema 3")
            return 0
        roc = executable(args.roc)
        pin = (ROOT / "nix/roc-version").read_text(encoding="utf-8").strip()
        if args.action == "build":
            record = build(roc, pin, args.entry, args.bundle, args.wasm_memory)
            print(f"Built {args.bundle / ARTIFACT} with Roc {record['compiler']['version']}")
        elif args.action == "build-app":
            record = build_app(roc, pin, args.web_dir, args.bundle)
            print(f"Built app recipe output {args.bundle / ARTIFACT} with Roc {record['compiler']['version']}")
        else:
            record = check(roc, pin, args.bundle, source=args.source)
            if args.json:
                print(json.dumps(record, sort_keys=True))
            else:
                print("Roc version, entrypoint and Wasm artifact match the receipt.")
        return 0
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
