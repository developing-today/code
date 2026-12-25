#!/usr/bin/env python3
"""Static audit, deduplication, zero-test-guarded batch verification, and Sheet
formula protection helpers for Google Drive patch-series exchange.

Pure standard-library CLI (zero network fetches). Implements guardrails from
Epic #27621 (#27624, #27625, #27626, #27627 foundation, #27628).

Argument contract (#3352):
  Every argument is declared and parsed strictly (allow_abbrev=False) on the
  root parser and every subparser before any file read, write, or subprocess.
  Unknown/abbreviated flags or invalid flag combinations exit 2.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from typing import Any
from urllib.parse import urlparse, urlunparse

ALLOWED_MANIFEST_STATUSES = {"ready", "landed", "superseded"}
DEFAULT_LANDED_FOLDER_ID = "1y76qyhTzQhU_SbAQu5JiK9ynIIojqJu3"
DEFAULT_SUPERSEDED_FOLDER_ID = "17MjwOPQMoosxtanzQZAdjxp7ZOEqmAVm"
ALLOWED_ARCHIVE_DISPOSITIONS = {"landed", "superseded", "duplicate"}
HUNK_RE = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")
DIFF_FILE_RE = re.compile(r"^\+\+\+ b/(.+)$")
URL_RE = re.compile(r'https?://[^\s\)\]>"]+')
RUST_GEN_IDENT_RE = re.compile(
    r"(?:"
    r"\blet\s+(?:mut\s+)?gen\b"
    r"|\bfn\s+gen\s*[<(]"
    r"|\bfor\s+gen\s+in\b"
    r"|\bstruct\s+gen\b"
    r"|\benum\s+gen\b"
    r"|\bmod\s+gen\b"
    r"|\bgen\s*:"
    r"|(?<![A-Za-z0-9_])gen\."
    r"|(?<![A-Za-z0-9_])&(?:mut\s+)?gen\b"
    r"|\(\s*gen\s*\)"
    r"|\(\s*gen\s*,"
    r"|,\s*gen\s*\)"
    r"|,\s*gen\s*,"
    r")"
)
CLIPPY_DENY_PATTERNS = (
    ".unwrap(",
    ".expect(",
    "panic!(",
    "todo!(",
    "unimplemented!(",
    "dbg!(",
)
RUST_PROP_ASSERT_INLINE_FORMAT_RE = re.compile(
    r'\bprop_assert!\(.*\bformat!\(\s*"[^"]*\{[A-Za-z_]'
)
RUST_PROP_ASSERT_MATCHES_BRACE_RE = re.compile(r"\bprop_assert!\(\s*matches!\([^)]*\{")
JAVA_COLLECTION_OF_RE = re.compile(r"\b(?:Set|Map|List)\.of\(")
JAVA_INSTANCEOF_PATTERN_RE = re.compile(
    r"\binstanceof\s+[A-Z][A-Za-z0-9_<>]*\s+[a-z][A-Za-z0-9_]*\b"
)


def strip_rust_comments_and_strings(line: str) -> str:
    """Remove line comments and simple double-quoted string literals."""
    out = []
    i = 0
    in_str = False
    n = len(line)
    while i < n:
        ch = line[i]
        if in_str:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == '"':
                in_str = False
            i += 1
            continue
        if ch == "/" and i + 1 < n and line[i + 1] == "/":
            break
        if ch == '"':
            in_str = True
            out.append('""')
            i += 1
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def audit_patch_bytes(
    raw: bytes,
    label: str,
    *,
    check_clippy_deny: bool = True,
) -> list[str]:
    """Audit one raw `.patch` byte payload and return a list of errors."""
    errors: list[str] = []
    if raw.startswith(b"\xef\xbb\xbf"):
        errors.append(
            f"{label}: contains UTF-8 BOM (likely Google Docs MIME conversion)"
        )
        raw = raw[3:]

    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError as exc:
        errors.append(f"{label}: invalid UTF-8: {exc}")
        return errors

    lines = text.splitlines()
    if not any(line.startswith("diff --git ") for line in lines):
        errors.append(f"{label}: missing 'diff --git ' header")
        return errors

    current_file: str | None = None
    in_hunk = False
    expected_old = 0
    expected_new = 0
    seen_old = 0
    seen_new = 0
    hunk_header_line = 0
    in_cfg_test = False

    def finalize_hunk() -> None:
        nonlocal in_hunk
        if in_hunk:
            if seen_old != expected_old or seen_new != expected_new:
                errors.append(
                    f"{label}:{hunk_header_line}: hunk line count mismatch "
                    f"(expected -{expected_old},+{expected_new}, "
                    f"got -{seen_old},+{seen_new})"
                )
            in_hunk = False

    for lineno, line in enumerate(lines, 1):
        if line == "-- ":
            finalize_hunk()
            break
        if line.startswith("diff --git "):
            finalize_hunk()
            current_file = None
            in_cfg_test = False
            continue
        if not in_hunk:
            m_file = DIFF_FILE_RE.match(line)
            if m_file:
                current_file = m_file.group(1)
                continue
            m_hunk = HUNK_RE.match(line)
            if m_hunk:
                expected_old = (
                    int(m_hunk.group(2)) if m_hunk.group(2) is not None else 1
                )
                expected_new = (
                    int(m_hunk.group(4)) if m_hunk.group(4) is not None else 1
                )
                seen_old = 0
                seen_new = 0
                hunk_header_line = lineno
                in_hunk = True
                continue
            continue

        # Inside a unified diff hunk
        if line.startswith("+++ ") or line.startswith("--- "):
            finalize_hunk()
            continue
        if line.startswith("@@ "):
            finalize_hunk()
            m_hunk = HUNK_RE.match(line)
            if m_hunk:
                expected_old = (
                    int(m_hunk.group(2)) if m_hunk.group(2) is not None else 1
                )
                expected_new = (
                    int(m_hunk.group(4)) if m_hunk.group(4) is not None else 1
                )
                seen_old = 0
                seen_new = 0
                hunk_header_line = lineno
                in_hunk = True
            continue
        if line.startswith("+"):
            seen_new += 1
            added = line[1:]
            if current_file and current_file.endswith(".rs"):
                code = strip_rust_comments_and_strings(added)
                if "#[cfg(test)]" in code:
                    in_cfg_test = True
                if RUST_GEN_IDENT_RE.search(code):
                    errors.append(
                        f"{label}:{lineno} ({current_file}): Rust Edition 2024 reserved "
                        f"keyword `gen` used as identifier: {added.strip()}"
                    )
                if (
                    check_clippy_deny
                    and "/src/" in current_file
                    and "/tests/" not in current_file
                    and not in_cfg_test
                ):
                    for pat in CLIPPY_DENY_PATTERNS:
                        if pat in code:
                            errors.append(
                                f"{label}:{lineno} ({current_file}): disallowed `{pat}` "
                                f"in non-test Rust source: {added.strip()}"
                            )
                            break
                uncommented = added.split("//", 1)[0]
                if RUST_PROP_ASSERT_INLINE_FORMAT_RE.search(uncommented):
                    errors.append(
                        f"{label}:{lineno} ({current_file}): inline `format!` variable capture "
                        f"inside `prop_assert!` fails macro expansion: {added.strip()}"
                    )
                if RUST_PROP_ASSERT_MATCHES_BRACE_RE.search(code):
                    errors.append(
                        f"{label}:{lineno} ({current_file}): `{{` inside `prop_assert!(matches!(...))` "
                        f"breaks format-string expansion; bind bool first: {added.strip()}"
                    )
            elif (
                current_file
                and current_file.startswith("pkgs/id/android/")
                and current_file.endswith(".java")
            ):
                jcode = added.split("//", 1)[0]
                if JAVA_COLLECTION_OF_RE.search(jcode):
                    errors.append(
                        f"{label}:{lineno} ({current_file}): Java 9+ Set/Map/List.of() "
                        f"incompatible with minSdk 26: {added.strip()}"
                    )
                if current_file.startswith(
                    "pkgs/id/android/app/"
                ) and JAVA_INSTANCEOF_PATTERN_RE.search(jcode):
                    errors.append(
                        f"{label}:{lineno} ({current_file}): Java 16+ pattern-matching instanceof "
                        f"rejected by check-android-shell.sh -source 8: {added.strip()}"
                    )
        elif line.startswith("-"):
            seen_old += 1
        elif line.startswith(" "):
            seen_old += 1
            seen_new += 1
        elif line.startswith("\\ No newline"):
            continue
        else:
            errors.append(
                f"{label}:{lineno}: corrupt hunk line missing diff prefix (+/-/' '): {line[:80]!r}"
            )
            finalize_hunk()

    finalize_hunk()
    return errors


def parse_sha256sums(sums_path: Path) -> dict[str, str]:
    mapping: dict[str, str] = {}
    for line in sums_path.read_text(encoding="utf-8-sig").splitlines():
        line = line.strip()
        if not line:
            continue
        parts = line.split(None, 1)
        if len(parts) == 2:
            digest, fname = parts[0].strip(), parts[1].strip().lstrip("*")
            mapping[fname] = digest.lower()
    return mapping


def audit_manifest(series_dir: Path, manifest_path: Path) -> list[str]:
    errors: list[str] = []
    raw = manifest_path.read_bytes()
    if raw.startswith(b"\xef\xbb\xbf"):
        errors.append(f"{manifest_path}: contains UTF-8 BOM")
        raw = raw[3:]
    try:
        data = json.loads(raw.decode("utf-8"))
    except Exception as exc:
        errors.append(f"{manifest_path}: invalid JSON: {exc}")
        return errors

    for key in (
        "schema_version",
        "status",
        "immutable",
        "base_sha",
        "patches",
        "verification",
    ):
        if key not in data:
            errors.append(f"{manifest_path}: missing required key '{key}'")
    if data.get("status") not in ALLOWED_MANIFEST_STATUSES:
        errors.append(f"{manifest_path}: invalid status {data.get('status')!r}")
    if data.get("immutable") is not True:
        errors.append(f"{manifest_path}: 'immutable' must be true")
    if not isinstance(data.get("base_sha"), str) or len(data["base_sha"]) < 7:
        errors.append(f"{manifest_path}: invalid base_sha {data.get('base_sha')!r}")
    ver = data.get("verification")
    if isinstance(ver, dict) and not isinstance(ver.get("compiled_by_producer"), bool):
        errors.append(
            f"{manifest_path}: verification.compiled_by_producer must be boolean"
        )

    disk_patches = sorted(p.name for p in series_dir.glob("*.patch"))
    man_patches = data.get("patches")
    if isinstance(man_patches, list):
        man_names = []
        for entry in man_patches:
            fname = entry.get("filename")
            sha = str(entry.get("sha256", "")).lower()
            if not fname:
                errors.append(f"{manifest_path}: patch entry missing filename")
                continue
            man_names.append(fname)
            fp = series_dir / fname
            if not fp.exists():
                errors.append(f"{manifest_path}: listed patch missing on disk: {fname}")
                continue
            actual = hashlib.sha256(fp.read_bytes()).hexdigest().lower()
            if sha and actual != sha:
                errors.append(
                    f"{manifest_path}: SHA-256 mismatch for {fname} (expected {sha}, got {actual})"
                )
        if disk_patches and sorted(man_names) != disk_patches:
            errors.append(
                f"{manifest_path}: patch list {sorted(man_names)} != disk {disk_patches}"
            )

    sums_path = series_dir / "SHA256SUMS"
    if sums_path.exists():
        sums_raw = sums_path.read_bytes()
        if sums_raw.startswith(b"\xef\xbb\xbf"):
            errors.append(f"{sums_path}: contains UTF-8 BOM")
        sums = parse_sha256sums(sums_path)
        for fname, expected in sums.items():
            fp = series_dir / fname
            if not fp.exists():
                errors.append(f"{sums_path}: missing file {fname}")
                continue
            actual = hashlib.sha256(fp.read_bytes()).hexdigest().lower()
            if actual != expected:
                errors.append(f"{sums_path}: SHA-256 mismatch for {fname}")
    return errors


def normalize_slug(value: str) -> str:
    s = Path(value).name.lower()
    if s.endswith(".patch"):
        s = s[:-6]
    s = re.sub(
        r"^\d{4}-?\d{2}-?\d{2}(?:t\d{2}-\d{2}-\d{2}z|\d{6})?_research_supplement[-_]",
        "",
        s,
    )
    s = re.sub(r"^research-supplement-", "", s)
    s = re.sub(r"^21513-b\d+-[a-z]\d+-[a-z]\d+-", "", s)
    s = re.sub(r"-21513-b\d+-v\d+$", "", s)
    s = re.sub(r"-v\d+$", "", s)
    s = re.sub(r"[^a-z0-9]+", "-", s).strip("-")
    return s


def canonicalize_url(url: str) -> str:
    raw = url.strip().rstrip(".,;)>]")
    parsed = urlparse(raw)
    if not parsed.scheme or not parsed.netloc:
        return raw.lower()
    scheme = (
        "https" if parsed.scheme.lower() in ("http", "https") else parsed.scheme.lower()
    )
    netloc = parsed.netloc.lower()
    path = parsed.path.rstrip("/")
    return urlunparse((scheme, netloc, path, parsed.params, parsed.query, ""))


def extract_urls_from_text(text: str) -> set[str]:
    urls: set[str] = set()
    keywords = (
        "primary source",
        "canonical",
        "source url",
        "url:",
        "sources",
        "source:",
    )
    in_source_list = False
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped:
            in_source_list = False
            continue
        low = stripped.lower()
        is_indented = line.startswith((" ", "\t"))
        if any(k in low for k in keywords):
            for u in URL_RE.findall(line):
                urls.add(canonicalize_url(u))
            in_source_list = stripped.endswith(":")
            continue
        if in_source_list:
            if is_indented:
                for u in URL_RE.findall(line):
                    urls.add(canonicalize_url(u))
                continue
            in_source_list = False
    m_src = re.search(r"##\s*\d*\.?\s*(?:Primary )?Sources?(.*)", text, re.S | re.I)
    if m_src:
        for u in URL_RE.findall(m_src.group(1)[:1500]):
            urls.add(canonicalize_url(u))
    return urls


def extract_touched_files_from_patch(text: str) -> set[str]:
    files: set[str] = set()
    for line in text.splitlines():
        m = DIFF_FILE_RE.match(line)
        if m:
            files.add(m.group(1))
    return files


def check_disjoint_series(series_dirs: list[Path]) -> list[str]:
    owner: dict[str, str] = {}
    errors: list[str] = []
    for sdir in series_dirs:
        patches = sorted(sdir.glob("*.patch")) if sdir.is_dir() else [sdir]
        for p in patches:
            txt = p.read_bytes().decode("utf-8-sig", errors="replace")
            for rel in extract_touched_files_from_patch(txt):
                prev = owner.get(rel)
                if prev is not None and prev != sdir.name:
                    errors.append(f"file overlap on '{rel}': {prev} vs {sdir.name}")
                else:
                    owner[rel] = sdir.name
    return errors


def parse_cargo_test_output(output: str) -> tuple[int, int, int]:
    """Return (run, passed, failed) totals parsed from `cargo test` output."""
    runs = [int(m.group(1)) for m in re.finditer(r"running (\d+) tests?", output)]
    results = [
        (int(m.group(1)), int(m.group(2)))
        for m in re.finditer(
            r"test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed", output
        )
    ]
    total_run = sum(runs)
    total_passed = sum(p for p, _ in results)
    total_failed = sum(f for _, f in results)
    return total_run, total_passed, total_failed


def _col_to_index(col: str) -> int:
    idx = 0
    for ch in col.upper():
        idx = idx * 26 + (ord(ch) - ord("A") + 1)
    return idx


def _parse_sheet_range(range_str: str) -> tuple[str, int, int, int, int]:
    if "!" in range_str:
        sheet, ref = range_str.split("!", 1)
    else:
        sheet, ref = "", range_str
    sheet = sheet.strip().strip("'").replace("''", "'")
    if ":" in ref:
        start_s, end_s = ref.split(":", 1)
    else:
        start_s = end_s = ref
    m1 = re.match(r"^([A-Za-z]+)(\d+)$", start_s.strip())
    m2 = re.match(r"^([A-Za-z]+)(\d+)$", end_s.strip())
    if not m1 or not m2:
        raise ValueError(f"unsupported A1 range syntax: {range_str!r}")
    c1, r1 = _col_to_index(m1.group(1)), int(m1.group(2))
    c2, r2 = _col_to_index(m2.group(1)), int(m2.group(2))
    return sheet, min(r1, r2), max(r1, r2), min(c1, c2), max(c1, c2)


def check_sheet_ops_against_formulas(
    formulas_by_sheet: dict[str, list[list[Any]]],
    ops: list[dict[str, Any]],
) -> list[str]:
    """Fail if any `write` or `clear` op targets a cell containing a formula."""
    errors: list[str] = []
    for i, op in enumerate(ops):
        kind = op.get("op", "")
        if kind not in ("write", "clear"):
            continue
        rng = op.get("range", "")
        sheet, r1, r2, c1, c2 = _parse_sheet_range(rng)
        grid = formulas_by_sheet.get(sheet, [])
        for r in range(r1, r2 + 1):
            if r - 1 >= len(grid):
                continue
            row = grid[r - 1]
            for c in range(c1, c2 + 1):
                if c - 1 >= len(row):
                    continue
                val = row[c - 1]
                if isinstance(val, str) and val.startswith("="):
                    errors.append(
                        f"op[{i}] ({kind} {rng}): overlaps formula cell "
                        f"'{sheet}'!R{r}C{c} ({val[:60]})"
                    )
    return errors


def cmd_audit_patch(args: argparse.Namespace) -> int:
    errors: list[str] = []
    checked = 0
    for raw_path in args.paths:
        path = Path(raw_path)
        if not path.exists():
            errors.append(f"{path}: does not exist")
            continue
        if path.is_dir():
            manifest = path / "MANIFEST.json"
            if manifest.exists():
                errors.extend(audit_manifest(path, manifest))
            elif args.require_manifest:
                errors.append(f"{path}: missing MANIFEST.json (atomic publish barrier)")
            patches = sorted(path.glob("*.patch"))
            if not patches:
                errors.append(f"{path}: no .patch files found")
            for p in patches:
                checked += 1
                errors.extend(
                    audit_patch_bytes(
                        p.read_bytes(),
                        str(p),
                        check_clippy_deny=not args.no_clippy_deny,
                    )
                )
        else:
            checked += 1
            errors.extend(
                audit_patch_bytes(
                    path.read_bytes(),
                    str(path),
                    check_clippy_deny=not args.no_clippy_deny,
                )
            )
            if args.manifest:
                errors.extend(audit_manifest(path.parent, Path(args.manifest)))

    payload = {"ok": len(errors) == 0, "checked_patches": checked, "errors": errors}
    if args.json:
        print(json.dumps(payload, indent=2))
    else:
        for e in errors:
            print(f"ERROR: {e}")
        print(
            f"audit-patch: {'OK' if not errors else 'FAILED'} ({checked} patches, {len(errors)} errors)"
        )
    return 0 if not errors else 1


def cmd_dedupe(args: argparse.Namespace) -> int:
    repo = Path(args.repo_root)
    doc_dir = repo / "doc"
    existing_doc_dirs: set[str] = set()
    norm_to_sources: dict[str, list[str]] = {}
    url_to_sources: dict[str, list[str]] = {}

    if doc_dir.is_dir():
        for entry in sorted(doc_dir.iterdir()):
            if not entry.is_dir():
                continue
            existing_doc_dirs.add(entry.name)
            if "research_supplement" in entry.name:
                ns = normalize_slug(entry.name)
                if len(ns) >= 8:
                    norm_to_sources.setdefault(ns, []).append(f"doc/{entry.name}")
                readme = entry / "README.md"
                if readme.exists():
                    for u in extract_urls_from_text(
                        readme.read_text(encoding="utf-8-sig", errors="replace")
                    ):
                        url_to_sources.setdefault(u, []).append(f"doc/{entry.name}")

    for test_root in [
        repo / "pkgs/id/tests",
        *sorted((repo / "pkgs/id/crates").glob("*/tests")),
    ]:
        if test_root.is_dir():
            for tf in test_root.glob("*.rs"):
                ns = normalize_slug(tf.stem)
                if len(ns) >= 8:
                    norm_to_sources.setdefault(ns, []).append(str(tf.relative_to(repo)))

    if args.published_json:
        pub = json.loads(Path(args.published_json).read_text(encoding="utf-8"))
        items = pub if isinstance(pub, list) else pub.get("files", pub.get("items", []))
        for it in items:
            nm = it.get("name", "")
            ns = normalize_slug(nm)
            if len(ns) >= 8:
                norm_to_sources.setdefault(ns, []).append(f"published/{nm}")

    collisions: list[dict[str, Any]] = []
    for cand in args.candidates:
        cpath = Path(cand)
        cname = cpath.name
        if args.allow_supersede and re.search(r"-v([2-9]|\d{2,})$", cname):
            continue
        c_norm = normalize_slug(cname)
        hits: list[str] = []
        if c_norm in norm_to_sources:
            hits.extend(f"exact_slug:{src}" for src in norm_to_sources[c_norm][:3])
        elif len(c_norm) >= 12:
            for existing_norm, srcs in norm_to_sources.items():
                if len(existing_norm) >= 12 and (
                    c_norm in existing_norm or existing_norm in c_norm
                ):
                    if srcs[0] != f"published/{cname}":
                        hits.append(f"partial_slug:{srcs[0]}")
                        break

        if cpath.exists():
            patches = sorted(cpath.glob("*.patch")) if cpath.is_dir() else [cpath]
            for p in patches:
                txt = p.read_bytes().decode("utf-8-sig", errors="replace")
                for m in re.finditer(r"^\+\+\+ b/doc/([^/]+)/", txt, re.M):
                    td = m.group(1)
                    if td in existing_doc_dirs:
                        hits.append(f"doc_dir:{td}")
                added_lines = "\n".join(
                    line[1:]
                    for line in txt.splitlines()
                    if line.startswith("+") and not line.startswith("+++")
                )
                for u in extract_urls_from_text(added_lines):
                    if u in url_to_sources:
                        hits.append(f"url:{u}->{url_to_sources[u][0]}")
            manifest = cpath / "MANIFEST.json" if cpath.is_dir() else None
            if manifest and manifest.exists():
                mj = json.loads(manifest.read_text(encoding="utf-8-sig"))
                for u in URL_RE.findall(mj.get("pr_description", "")):
                    cu = canonicalize_url(u)
                    if cu in url_to_sources:
                        hits.append(f"manifest_url:{cu}->{url_to_sources[cu][0]}")

        # Filter self-match inside published listing
        hits = [h for h in dict.fromkeys(hits) if not h.endswith(f"published/{cname}")]
        if hits:
            collisions.append({"candidate": cname, "collisions": hits})

    payload = {
        "ok": len(collisions) == 0,
        "checked": len(args.candidates),
        "collisions": collisions,
    }
    if args.json:
        print(json.dumps(payload, indent=2))
    else:
        for col in collisions:
            print(f"COLLISION: {col['candidate']} -> {', '.join(col['collisions'])}")
        print(
            f"dedupe: {'OK' if not collisions else 'COLLISIONS FOUND'} ({len(args.candidates)} checked, {len(collisions)} collisions)"
        )
    return 0 if not collisions else 1


def cmd_verify_batch(args: argparse.Namespace) -> int:
    errors: list[str] = []
    if args.patches:
        pdirs = [Path(p) for p in args.patches]
        for pdir in pdirs:
            sums = pdir / "SHA256SUMS"
            if pdir.is_dir() and sums.exists():
                res = subprocess.run(
                    ["sha256sum", "-c", "SHA256SUMS"],
                    cwd=pdir,
                    text=True,
                    capture_output=True,
                )
                if res.returncode != 0:
                    errors.append(
                        f"{pdir}: SHA256SUMS failed: {res.stderr.strip() or res.stdout.strip()}"
                    )
        errors.extend(check_disjoint_series(pdirs))

    target_results: list[dict[str, Any]] = []
    cargo_cwd = Path(args.cargo_cwd or args.repo_root)
    env = os.environ.copy()
    env["CARGO_INCREMENTAL"] = "0"
    for spec in args.target or []:
        if "::" in spec:
            crate, tgt = spec.split("::", 1)
            cmd = (
                ["cargo", "test", "-p", crate, "--lib"]
                if tgt == "--lib"
                else ["cargo", "test", "-p", crate, "--test", tgt]
            )
        else:
            cmd = ["cargo", "test", "-p", spec, "--lib"]
        proc = subprocess.run(
            cmd, cwd=cargo_cwd, env=env, text=True, capture_output=True
        )
        out = proc.stdout + "\n" + proc.stderr
        n_run, n_pass, n_fail = parse_cargo_test_output(out)
        ok = proc.returncode == 0 and n_run > 0 and n_fail == 0 and n_pass == n_run
        target_results.append(
            {
                "target": spec,
                "rc": proc.returncode,
                "run": n_run,
                "passed": n_pass,
                "failed": n_fail,
                "ok": ok,
            }
        )
        if not ok:
            reason = (
                "zero tests executed"
                if (proc.returncode == 0 and n_run == 0)
                else f"rc={proc.returncode} failed={n_fail}"
            )
            errors.append(f"{spec}: {reason}")

    payload = {"ok": len(errors) == 0, "targets": target_results, "errors": errors}
    if args.json:
        print(json.dumps(payload, indent=2))
    else:
        for t in target_results:
            print(
                f"{'PASS' if t['ok'] else 'FAIL'} {t['target']}: {t['passed']}/{t['run']} (failed={t['failed']})"
            )
        for e in errors:
            print(f"ERROR: {e}")
    return 0 if not errors else 1


def _load_formulas_map(
    formulas_path: Path, default_sheet: str
) -> dict[str, list[list[Any]]]:
    formulas_raw = json.loads(formulas_path.read_text(encoding="utf-8"))
    if isinstance(formulas_raw, list):
        return {default_sheet: formulas_raw}
    if "values" in formulas_raw and isinstance(formulas_raw["values"], list):
        return {default_sheet: formulas_raw["values"]}
    return formulas_raw


def plan_drive_archive(
    entries: list[dict[str, Any]],
    *,
    repo_root: Path,
    main_ref: str = "origin/main",
    landed_folder_id: str = DEFAULT_LANDED_FOLDER_ID,
    superseded_folder_id: str = DEFAULT_SUPERSEDED_FOLDER_ID,
    ancestor_checker: Any | None = None,
) -> tuple[list[dict[str, Any]], list[str]]:
    """Build non-destructive Drive folder moves and verify landed SHAs are ancestors of main_ref."""
    moves: list[dict[str, Any]] = []
    errors: list[str] = []

    def default_is_ancestor(sha: str) -> bool:
        res = subprocess.run(
            ["git", "merge-base", "--is-ancestor", sha, main_ref],
            cwd=repo_root,
            text=True,
            capture_output=True,
        )
        return res.returncode == 0

    check_ancestor = ancestor_checker or default_is_ancestor
    for idx, entry in enumerate(entries):
        folder_id = str(entry.get("folder_id", "")).strip()
        folder_name = str(entry.get("folder_name", "")).strip() or folder_id
        disposition = str(entry.get("disposition", "")).strip().lower()
        merge_sha = str(entry.get("merge_sha", "") or "").strip()

        if not folder_id:
            errors.append(f"entry[{idx}] ({folder_name}): missing folder_id")
            continue
        if disposition not in ALLOWED_ARCHIVE_DISPOSITIONS:
            errors.append(
                f"entry[{idx}] ({folder_name}): invalid disposition {disposition!r} "
                f"(expected one of {sorted(ALLOWED_ARCHIVE_DISPOSITIONS)})"
            )
            continue

        if disposition == "landed":
            if not merge_sha:
                errors.append(
                    f"entry[{idx}] ({folder_name}): landed disposition requires merge_sha"
                )
                continue
            if not check_ancestor(merge_sha):
                errors.append(
                    f"entry[{idx}] ({folder_name}): merge_sha {merge_sha} is not an ancestor of {main_ref}"
                )
                continue
            dest = landed_folder_id
        else:
            dest = superseded_folder_id

        moves.append(
            {
                "folder_id": folder_id,
                "folder_name": folder_name,
                "disposition": disposition,
                "merge_sha": merge_sha or None,
                "dest_folder_id": dest,
            }
        )
    return moves, errors


def cmd_archive(args: argparse.Namespace) -> int:
    raw = json.loads(Path(args.disposition_json).read_text(encoding="utf-8"))
    entries = (
        raw if isinstance(raw, list) else raw.get("entries", raw.get("folders", []))
    )
    if not isinstance(entries, list):
        print(
            "ERROR: disposition JSON must be a list or contain an 'entries'/'folders' list"
        )
        return 1

    moves, errors = plan_drive_archive(
        entries,
        repo_root=Path(args.repo_root),
        main_ref=args.main_ref,
        landed_folder_id=args.landed_folder_id,
        superseded_folder_id=args.superseded_folder_id,
    )

    sheet_ops_checked = 0
    if (args.formulas_json is not None) != (args.ops_json is not None):
        errors.append("both --formulas-json and --ops-json must be supplied together")
    elif args.formulas_json is not None and args.ops_json is not None:
        if not args.formulas_json.strip() or not args.ops_json.strip():
            errors.append(
                "--formulas-json and --ops-json must be non-empty file paths"
            )
        else:
            formulas_map = _load_formulas_map(Path(args.formulas_json), args.sheet_name)
            ops = json.loads(Path(args.ops_json).read_text(encoding="utf-8"))
            sheet_ops_checked = len(ops)
            errors.extend(check_sheet_ops_against_formulas(formulas_map, ops))

    executed = 0
    if args.execute and not errors:
        for mv in moves:
            res = subprocess.run(
                ["gdrive", "mutate", "mv", mv["folder_id"], mv["dest_folder_id"]],
                text=True,
                capture_output=True,
            )
            if res.returncode != 0:
                errors.append(
                    f"gdrive mutate mv failed for {mv['folder_name']} ({mv['folder_id']}): "
                    f"{res.stderr.strip() or res.stdout.strip()}"
                )
            else:
                executed += 1

    payload = {
        "ok": len(errors) == 0,
        "mode": "execute" if args.execute else "dry-run",
        "planned_moves": moves,
        "executed_moves": executed,
        "sheet_ops_checked": sheet_ops_checked,
        "errors": errors,
    }
    if args.json:
        print(json.dumps(payload, indent=2))
    else:
        for e in errors:
            print(f"ERROR: {e}")
        print(
            f"archive ({payload['mode']}): {'OK' if not errors else 'BLOCKED'} "
            f"({len(moves)} planned, {executed} moved, {sheet_ops_checked} sheet ops checked, "
            f"{len(errors)} errors)"
        )
    return 0 if not errors else 1


def cmd_check_sheet_ops(args: argparse.Namespace) -> int:
    formulas_by_sheet = _load_formulas_map(Path(args.formulas_json), args.sheet_name)
    ops = json.loads(Path(args.ops_json).read_text(encoding="utf-8"))
    errors = check_sheet_ops_against_formulas(formulas_by_sheet, ops)
    payload = {"ok": len(errors) == 0, "ops_checked": len(ops), "errors": errors}
    if args.json:
        print(json.dumps(payload, indent=2))
    else:
        for e in errors:
            print(f"ERROR: {e}")
        print(
            f"check-sheet-ops: {'OK' if not errors else 'BLOCKED'} ({len(ops)} ops, {len(errors)} formula conflicts)"
        )
    return 0 if not errors else 1


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        description="Drive patch-series exchange audit, dedupe, and landing guardrails.",
        allow_abbrev=False,
    )
    sub = p.add_subparsers(dest="command", required=True)

    pa = sub.add_parser(
        "audit-patch",
        help="Audit .patch files and optional MANIFEST.json/SHA256SUMS.",
        allow_abbrev=False,
    )
    pa.add_argument("paths", nargs="+")
    pa.add_argument(
        "--manifest", help="Explicit MANIFEST.json path for single-patch audit."
    )
    pa.add_argument("--require-manifest", action="store_true")
    pa.add_argument("--no-clippy-deny", action="store_true")
    pa.add_argument("--json", action="store_true")
    pa.set_defaults(func=cmd_audit_patch)

    pd = sub.add_parser(
        "dedupe",
        help="Check candidates for slug, doc/ dir, and URL collisions.",
        allow_abbrev=False,
    )
    pd.add_argument("--repo-root", default=".")
    pd.add_argument(
        "--published-json", help="Optional cached Drive published/ JSON listing."
    )
    pd.add_argument("--allow-supersede", action="store_true")
    pd.add_argument("--json", action="store_true")
    pd.add_argument("candidates", nargs="+")
    pd.set_defaults(func=cmd_dedupe)

    pv = sub.add_parser(
        "verify-batch",
        help="Verify disjoint patches, SHA256SUMS, and cargo test targets (>0 tests).",
        allow_abbrev=False,
    )
    pv.add_argument("--repo-root", default=".")
    pv.add_argument("--cargo-cwd")
    pv.add_argument("--patches", nargs="*", default=[])
    pv.add_argument("--target", action="append", default=[])
    pv.add_argument("--json", action="store_true")
    pv.set_defaults(func=cmd_verify_batch)

    ps = sub.add_parser(
        "check-sheet-ops",
        help="Ensure gsheets mutate batch ops never overwrite formula cells.",
        allow_abbrev=False,
    )
    ps.add_argument("--formulas-json", required=True)
    ps.add_argument("--ops-json", required=True)
    ps.add_argument("--sheet-name", default="Summary & Census")
    ps.add_argument("--json", action="store_true")
    ps.set_defaults(func=cmd_check_sheet_ops)

    par = sub.add_parser(
        "archive",
        help="Verify landed merge SHAs and move Drive published/ folders to landed/ or superseded/ (dry-run by default).",
        allow_abbrev=False,
    )
    par.add_argument("--disposition-json", required=True)
    par.add_argument("--repo-root", default=".")
    par.add_argument("--main-ref", default="origin/main")
    par.add_argument("--landed-folder-id", default=DEFAULT_LANDED_FOLDER_ID)
    par.add_argument("--superseded-folder-id", default=DEFAULT_SUPERSEDED_FOLDER_ID)
    par.add_argument("--formulas-json")
    par.add_argument("--ops-json")
    par.add_argument("--sheet-name", default="Summary & Census")
    par.add_argument(
        "--execute",
        action="store_true",
        help="Actually run gdrive mutate mv (default is dry-run).",
    )
    par.add_argument("--json", action="store_true")
    par.set_defaults(func=cmd_archive)
    return p


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.command == "archive":
        if not args.disposition_json.strip():
            parser.error("--disposition-json must be a non-empty file path")
        if args.formulas_json is not None and not args.formulas_json.strip():
            parser.error("--formulas-json must be a non-empty file path")
        if args.ops_json is not None and not args.ops_json.strip():
            parser.error("--ops-json must be a non-empty file path")
        if (args.formulas_json is not None) != (args.ops_json is not None):
            parser.error(
                "both --formulas-json and --ops-json must be supplied together"
            )
    return int(args.func(args))


if __name__ == "__main__":
    sys.exit(main())
