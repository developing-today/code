#!/usr/bin/env python3
"""Verify a checked-in offline recovery fixture without network access.

Command-line contract: exactly `verify FIXTURE-DIR`. Unknown commands,
flags, extra positionals, and flag-shaped fixture paths are usage errors.
This command reads only; it starts no subprocess and writes no files.
"""

import hashlib
import json
import os
from pathlib import Path
import re
import stat

SCHEMA = "id-preservation-fixture/v1"
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
MAX_MANIFEST_BYTES = 1_048_576
MAX_COMPONENT_BYTES = 268_435_456
# Known optional fields from the checked-in fixture are allowed; anything
# else is refused so a misspelled field cannot silently drop a check.
MANIFEST_FIELDS = {
    "schema", "fixture_id", "application", "runtime", "toolchain",
    "examples", "build_instructions", "launch_instructions", "components",
    "captured_at", "recovery", "source_commit",
}
APPLICATION_FIELDS = {"id", "name", "version", "entrypoint", "permissions", "purity"}
RUNTIME_FIELDS = {
    "host_abi", "interpreter", "interpreter_version", "availability",
    "fallback_instructions", "abi_path", "abi_version",
}
COMPONENT_FIELDS = {
    "id", "kind", "availability", "required", "rights", "files",
    "locator", "content_id", "fallback",
}
FILE_FIELDS = {
    "path", "size_bytes", "sha256",
    "packaging_transform", "source_git_blob", "source_sha256",
}
RIGHTS_FIELDS = {"license", "evidence"}
FALLBACK_FIELDS = {"mode", "instructions"}
EXAMPLE_FIELDS = {"input", "output", "oracle"}


def _display(value: object) -> str:
    """Render an untrusted value on one diagnostic line (#23995).

    Raw interpolation lets a newline forge extra ERROR/VERIFIED lines
    and a lone surrogate (JSON \\ud800, surrogateescape filename) make
    printing raise UnicodeEncodeError; repr() escapes both. Printable
    values keep their existing plain form.
    """
    text = str(value)
    try:
        text.encode("utf-8")
    except UnicodeEncodeError:
        return repr(text)
    if any(ord(char) < 0x20 or ord(char) == 0x7F for char in text):
        return repr(text)
    return text


def _reject_duplicate_keys(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate manifest key: {_display(key)}")
        result[key] = value
    return result


def _safe_relative(root: Path, raw: object) -> Path | None:
    if not isinstance(raw, str) or not raw or Path(raw).is_absolute():
        return None
    if ".." in Path(raw).parts:
        return None
    path = root / raw
    try:
        path.resolve(strict=False).relative_to(root.resolve())
    except (OSError, ValueError):
        return None
    return path


def _unknown_fields(value: object, allowed: set[str]) -> list[str]:
    if not isinstance(value, dict):
        return []
    return sorted(set(value) - allowed)


def _has_rights_evidence(value: object) -> bool:
    if not isinstance(value, dict) or _unknown_fields(value, RIGHTS_FIELDS):
        return False
    license_name = value.get("license")
    evidence = value.get("evidence")
    evidence_ok = (
        isinstance(evidence, str) and bool(evidence.strip())
    ) or (
        isinstance(evidence, list)
        and bool(evidence)
        and all(isinstance(item, str) and item.strip() for item in evidence)
    )
    return isinstance(license_name, str) and bool(license_name.strip()) and evidence_ok


def verify_fixture(fixture: Path | str | os.PathLike[str]) -> dict[str, object]:
    """Verify bundled bytes and report identifier-only dependencies separately."""
    errors: list[str] = []
    verified_bytes: list[str] = []
    identifier_only: list[str] = []
    if not isinstance(fixture, (str, os.PathLike)):
        return {
            "ok": False,
            "errors": ["fixture path must be a filesystem path"],
            "verified_bytes": verified_bytes,
            "identifier_only": identifier_only,
            "unmanifested_files": [],
        }
    text = os.fspath(fixture)
    # Boundary (#23669): a lone-surrogate path leaked UnicodeEncodeError
    # and a byte-overlong path leaked OSError from resolve(); both are
    # invalid fixture paths and must be reported, not raised.
    try:
        encodable = isinstance(text, str) and len(text.encode("utf-8")) <= 4096
    except UnicodeEncodeError:
        encodable = False
    if not isinstance(text, str) or not text or "\x00" in text or not encodable:
        # An empty path would resolve to the caller's cwd and verify
        # whatever manifest happens to live there; a NUL leaks ValueError
        # out of resolve(). Both are invalid fixture paths, reported here.
        return {
            "ok": False,
            "errors": ["fixture path must be a non-empty filesystem path"],
            "verified_bytes": verified_bytes,
            "identifier_only": identifier_only,
            "unmanifested_files": [],
        }
    fixture = Path(text)
    try:
        root = fixture.resolve()
        is_dir = root.is_dir()
    except (OSError, ValueError):
        root, is_dir = fixture, False
    if not is_dir:
        return {
            "ok": False,
            "errors": [f"fixture directory does not exist: {_display(fixture)}"],
            "verified_bytes": verified_bytes,
            "identifier_only": identifier_only,
            "unmanifested_files": [],
        }

    manifest_path = root / "manifest.json"
    if manifest_path.is_symlink() and not manifest_path.resolve().is_relative_to(root):
        return {
            "ok": False,
            "errors": ["manifest.json resolves outside the fixture directory"],
            "verified_bytes": verified_bytes,
            "identifier_only": identifier_only,
            "unmanifested_files": [],
        }
    # Boundary (#23669): opening a FIFO manifest blocks forever; the
    # manifest must be a regular file, like every component file.
    try:
        manifest_mode = manifest_path.stat().st_mode
    except OSError:
        manifest_mode = None
    if manifest_mode is not None and not stat.S_ISREG(manifest_mode):
        return {
            "ok": False,
            "errors": ["manifest.json is not a regular file"],
            "verified_bytes": verified_bytes,
            "identifier_only": identifier_only,
            "unmanifested_files": [],
        }
    try:
        with manifest_path.open("rb") as stream:
            raw_manifest = stream.read(MAX_MANIFEST_BYTES + 1)
        if len(raw_manifest) > MAX_MANIFEST_BYTES:
            raise ValueError(f"manifest.json exceeds {MAX_MANIFEST_BYTES} bytes")
        manifest = json.loads(
            raw_manifest.decode("utf-8"), object_pairs_hook=_reject_duplicate_keys
        )
    except (OSError, UnicodeError, ValueError, RecursionError) as error:
        return {
            "ok": False,
            "errors": [f"cannot read manifest.json: {_display(error)}"],
            "verified_bytes": verified_bytes,
            "identifier_only": identifier_only,
            "unmanifested_files": [],
        }

    if not isinstance(manifest, dict) or manifest.get("schema") != SCHEMA:
        errors.append(f"manifest schema must be {SCHEMA}")
        manifest = {}
    for field in _unknown_fields(manifest, MANIFEST_FIELDS):
        errors.append(f"unknown manifest field: {_display(field)}")

    fixture_id = manifest.get("fixture_id")
    if not isinstance(fixture_id, str) or not fixture_id.strip():
        errors.append("manifest fixture_id must be a non-empty string")

    # Allowlisted provenance fields must still be well-formed (#23995):
    # previously any JSON value passed unchecked.
    captured_at = manifest.get("captured_at")
    if captured_at is not None and (
        not isinstance(captured_at, str)
        or re.fullmatch(
            r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})",
            captured_at,
        )
        is None
    ):
        errors.append("manifest captured_at must be an ISO-8601 timestamp")
    source_commit = manifest.get("source_commit")
    if source_commit is not None and (
        not isinstance(source_commit, str)
        or re.fullmatch(r"[0-9a-f]{40}", source_commit) is None
    ):
        errors.append("manifest source_commit must be a 40-hex commit id")
    recovery = manifest.get("recovery")
    if recovery is not None and (
        not isinstance(recovery, dict)
        or not recovery
        or not all(
            isinstance(value, str) and value.strip()
            or (
                isinstance(value, list)
                and bool(value)
                and all(isinstance(item, str) and item.strip() for item in value)
            )
            for value in recovery.values()
        )
    ):
        errors.append(
            "manifest recovery must map names to non-empty strings or string lists"
        )

    application = manifest.get("application")
    if not isinstance(application, dict) or not all(
        isinstance(application.get(field), str) and application[field].strip()
        for field in ("id", "name", "version", "entrypoint")
    ):
        errors.append("manifest application must name id, name, version, and entrypoint")
        entrypoint = None
    else:
        entrypoint = application["entrypoint"]
    for field in _unknown_fields(application, APPLICATION_FIELDS):
        errors.append(f"unknown application field: {_display(field)}")

    runtime = manifest.get("runtime")
    if not isinstance(runtime, dict) or not all(
        isinstance(runtime.get(field), str) and runtime[field].strip()
        for field in ("host_abi", "interpreter", "interpreter_version", "availability", "fallback_instructions")
    ):
        errors.append("manifest runtime must identify the host ABI, interpreter/version, availability, and fallback")
    for field in _unknown_fields(runtime, RUNTIME_FIELDS):
        errors.append(f"unknown runtime field: {_display(field)}")

    toolchain = manifest.get("toolchain")
    if not isinstance(toolchain, dict) or not toolchain:
        errors.append("manifest toolchain must record observed/pinned tool versions")
    else:
        for name, observation in toolchain.items():
            if not isinstance(name, str) or not isinstance(observation, dict):
                errors.append("toolchain entries must map tool names to observation objects")
                continue
            if not any(isinstance(observation.get(field), str) and observation[field].strip() for field in ("version", "status")):
                errors.append(f"toolchain entry lacks an observed version/status: {_display(name)}")

    examples = manifest.get("examples")
    if not isinstance(examples, list) or len(examples) < 2:
        errors.append("manifest must include at least two known input/output examples")
    else:
        for index, example in enumerate(examples, start=1):
            if not isinstance(example, dict) or not all(
                isinstance(example.get(field), str) and example[field].strip()
                for field in ("input", "output")
            ):
                errors.append(f"example {index} must include non-empty input and output strings")
            for field in _unknown_fields(example, EXAMPLE_FIELDS):
                errors.append(f"unknown example {index} field: {_display(field)}")

    for field in ("build_instructions", "launch_instructions"):
        steps = manifest.get(field)
        if not isinstance(steps, list) or not steps or any(not isinstance(step, str) or not step.strip() for step in steps):
            errors.append(f"manifest {_display(field)} must contain non-empty instruction strings")

    components = manifest.get("components")
    if not isinstance(components, list) or not components:
        errors.append("manifest components must be a non-empty array")
        components = []

    component_ids: set[str] = set()
    declared_paths: set[str] = {"manifest.json"}
    verified_paths: set[str] = set()
    for component in components:
        if not isinstance(component, dict):
            errors.append("component entries must be objects")
            continue
        component_id = component.get("id")
        availability = component.get("availability")
        required = component.get("required")
        if not isinstance(component_id, str) or not component_id.strip():
            errors.append("component id must be a non-empty string")
            continue
        if component_id in component_ids:
            errors.append(f"duplicate component id: {_display(component_id)}")
            continue
        component_ids.add(component_id)
        component_ok = True
        for field in _unknown_fields(component, COMPONENT_FIELDS):
            errors.append(f"unknown component field in {_display(component_id)}: {_display(field)}")
            component_ok = False
        if required is not None and not isinstance(required, bool):
            errors.append(f"component required must be a boolean: {_display(component_id)}")
            component_ok = False

        if availability == "bundled":
            files = component.get("files")
            rights = component.get("rights")
            if not isinstance(files, list) or not files:
                errors.append(f"bundled component has no files: {_display(component_id)}")
                component_ok = False
                files = []
            if not _has_rights_evidence(rights):
                errors.append(f"bundled component lacks redistribution-rights evidence: {_display(component_id)}")
                component_ok = False
            for file in files:
                if not isinstance(file, dict):
                    errors.append(f"invalid file record in component: {_display(component_id)}")
                    component_ok = False
                    continue
                for field in _unknown_fields(file, FILE_FIELDS):
                    errors.append(f"unknown file field in {_display(component_id)}: {_display(field)}")
                    component_ok = False
                raw_path = file.get("path")
                path = _safe_relative(root, raw_path)
                if path is None:
                    errors.append(f"unsafe or invalid path in {_display(component_id)}: {raw_path!r}")
                    component_ok = False
                    continue
                rel = path.relative_to(root).as_posix()
                if rel in declared_paths:
                    errors.append(f"duplicate fixture path: {_display(rel)}")
                    component_ok = False
                    continue
                declared_paths.add(rel)
                expected_size = file.get("size_bytes")
                expected_digest = file.get("sha256")
                if (
                    not isinstance(expected_size, int)
                    or isinstance(expected_size, bool)
                    or not 0 <= expected_size <= MAX_COMPONENT_BYTES
                ):
                    errors.append(f"invalid size_bytes for {_display(component_id)}: {_display(rel)}")
                    component_ok = False
                    continue
                if not isinstance(expected_digest, str) or SHA256_RE.fullmatch(expected_digest) is None:
                    errors.append(f"invalid sha256 for {_display(component_id)}: {_display(rel)}")
                    component_ok = False
                    continue
                if path.is_symlink() or (path.exists() and not path.is_file()):
                    errors.append(f"component path is not a regular file: {_display(component_id)} ({_display(rel)})")
                    component_ok = False
                    continue
                digest = hashlib.sha256()
                actual_size = 0
                try:
                    with path.open("rb") as stream:
                        while chunk := stream.read(1_048_576):
                            actual_size += len(chunk)
                            if actual_size > MAX_COMPONENT_BYTES:
                                break
                            digest.update(chunk)
                except OSError:
                    if required is True:
                        errors.append(f"missing required component: {_display(component_id)} ({_display(rel)})")
                    else:
                        errors.append(f"missing optional component: {_display(component_id)} ({_display(rel)})")
                    component_ok = False
                    continue
                file_ok = True
                if actual_size != expected_size:
                    errors.append(f"size mismatch: {_display(component_id)} ({_display(rel)})")
                    component_ok = False
                    file_ok = False
                if digest.hexdigest() != expected_digest:
                    errors.append(f"digest mismatch: {_display(component_id)} ({_display(rel)})")
                    component_ok = False
                    file_ok = False
                if file_ok:
                    verified_paths.add(rel)
            if component_ok:
                verified_bytes.append(component_id)
        elif availability == "identifier-only":
            locator = component.get("locator")
            content_id = component.get("content_id")
            fallback = component.get("fallback")
            if not isinstance(locator, str) or not locator.strip():
                errors.append(f"identifier-only component has no locator: {_display(component_id)}")
                component_ok = False
            if content_id is not None and (not isinstance(content_id, str) or not content_id.strip()):
                errors.append(f"invalid content_id for identifier-only component: {_display(component_id)}")
                component_ok = False
            if not _has_rights_evidence(component.get("rights")):
                errors.append(f"identifier-only component lacks rights/fallback evidence: {_display(component_id)}")
                component_ok = False
            if not isinstance(fallback, dict) or not isinstance(fallback.get("instructions"), str) or not fallback["instructions"].strip():
                errors.append(f"identifier-only component lacks a usable fallback: {_display(component_id)}")
                component_ok = False
            for field in _unknown_fields(fallback, FALLBACK_FIELDS):
                errors.append(f"unknown fallback field in {_display(component_id)}: {_display(field)}")
                component_ok = False
            if component_ok:
                identifier_only.append(component_id)
        else:
            errors.append(f"unknown availability for component {_display(component_id)}: {availability!r}")

    if entrypoint is not None and entrypoint not in verified_paths:
        errors.append(
            f"application entrypoint is not a verified bundled file: {_display(entrypoint)}"
        )

    actual_paths = set()
    for path in root.rglob("*"):
        if path == manifest_path:
            continue
        rel = path.relative_to(root).as_posix()
        if path.is_symlink() or (not path.is_dir() and not path.is_file()):
            # Symlinks and non-regular files (FIFO/socket/device) can hide
            # unmanifested content from the file-set comparison.
            actual_paths.add(rel)
        elif path.is_file():
            actual_paths.add(rel)
    unmanifested = sorted(actual_paths - declared_paths)
    if unmanifested:
        errors.extend(f"unmanifested fixture file: {_display(path)}" for path in unmanifested)

    return {
        "ok": not errors,
        "fixture_id": fixture_id if isinstance(fixture_id, str) else None,
        "errors": errors,
        "verified_bytes": verified_bytes,
        "identifier_only": identifier_only,
        "unmanifested_files": unmanifested,
    }


CALC_FIXTURE = "calc-basic-offline-recovery-v1"
CALC_SAVE = "save/calc-basic.snapshot.json"
CALC_SAVE_SHA256 = "dae19edc7673ff0c029f99544516d6ea194269d04219bb87afc733ac35ecb2aa"
CALC_SAVE_BYTES = 81


def export_calc_save(fixture: Path, report: dict[str, object]) -> str:
    """Render the independently pinned synthetic save, not its unavailable guest."""
    import stat

    if report.get("fixture_id") != CALC_FIXTURE:
        raise ValueError("read-only export is only for the Calculator recovery fixture v1")
    root = fixture.resolve()
    path = _safe_relative(root, CALC_SAVE)
    if path is None or path.is_symlink():
        raise ValueError("Calculator save must be a regular bundled file")
    # Refuse magic files before trying to open them; protect against a
    # file being replaced during open, and bound all reads even on mismatch.
    meta = path.lstat()
    if not stat.S_ISREG(meta.st_mode) or meta.st_size != CALC_SAVE_BYTES:
        raise ValueError("Calculator save has the wrong size or file type")
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
    with os.fdopen(os.open(path, flags), "rb") as stream:
        opened = os.fstat(stream.fileno())
        if not stat.S_ISREG(opened.st_mode) or (
            opened.st_dev, opened.st_ino, opened.st_size
        ) != (meta.st_dev, meta.st_ino, meta.st_size):
            raise ValueError("Calculator save changed while opening it")
        raw = stream.read(CALC_SAVE_BYTES + 1)
    if hashlib.sha256(raw).hexdigest() != CALC_SAVE_SHA256:
        raise ValueError("Calculator save does not match the pinned SHA-256")
    data = json.loads(raw)
    lines = [
        "Calculator saved state (read-only; no app executed)",
        f"Answer: {data['ans']}",
        f"Memory: {data['mem']}",
        f"Saved steps: {data['steps']}",
        "Tape:",
    ]
    lines.extend(f"  {entry['expr']} = {entry['result']}" for entry in data["tape"])
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    import sys

    args = sys.argv[1:] if argv is None else argv
    if (
        not isinstance(args, (list, tuple))
        or len(args) != 2
        or not all(isinstance(arg, str) for arg in args)
        or args[0] not in {"verify", "export-calc-save"}
        or args[1].startswith("-")
    ):
        print(f"usage: {Path(sys.argv[0]).name} {{verify|export-calc-save}} FIXTURE-DIR", file=sys.stderr)
        return 2
    report = verify_fixture(Path(args[1]))
    for error in report["errors"]:
        print(f"ERROR: {_display(error)}", file=sys.stderr)
    if args[0] == "export-calc-save":
        try:
            exported = export_calc_save(Path(args[1]), report)
        except (OSError, ValueError) as error:
            print(f"ERROR: {_display(error)}", file=sys.stderr)
            return 1
        print(exported)
        return 0
    if report["ok"]:
        print(
            f"VERIFIED {_display(report['fixture_id'])}: "
            f"{len(report['verified_bytes'])} byte components, "
            f"{len(report['identifier_only'])} identifier-only references; offline, no network used"
        )
        return 0
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
