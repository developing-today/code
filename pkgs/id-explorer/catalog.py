"""Usage: catalog.py --write | --check | --write-vendored-cartridges | --provenance-json [--dt-repo-url URL]. Derive the catalog from packaged ID manifests."""

import argparse
import hashlib
import importlib.util
import json
import os
import re
import subprocess
import sys
import tomllib
import unicodedata
from pathlib import Path, PurePosixPath
from urllib.parse import quote, unquote, urlsplit

REPO_ORG = "developing-today"
REPO_NAME = "code"
REPO_FULL_NAME = f"{REPO_ORG}/{REPO_NAME}"
REPO_BASE_URL = f"https://github.com/{REPO_FULL_NAME}"
DEFAULT_DT_REPO_PROVIDER = "cloudflare-r2"
REPO_LICENSE_FILES = (
    ("LICENSE-MIT", "MIT"),
    ("LICENSE-APACHE-2.0", "Apache-2.0"),
    ("NOTICE", "MIT"),
)
REPO_DEFAULT_LICENSE = "MIT OR Apache-2.0"
REPO_DEFAULT_LICENSE_SOURCE = "repo-default"
REPO_DEFAULT_AUTHOR = "developing.today LLC & contributors"
REPO_DEFAULT_COPYRIGHT = "Copyright developing.today LLC & contributors to the project."
SHA40_RE = re.compile(r"^[0-9a-f]{40}$")
SHA64_RE = re.compile(r"^[0-9a-f]{64}$")
VENDORED_CARTRIDGES_SCHEMA = "id.vendored-cartridges/v1"
_VENDORED_CARTRIDGE_ID_RE = re.compile(
    r"^[a-z0-9]+(?:-[a-z0-9]+)*/[a-z0-9]+(?:-[a-z0-9]+)*$"
)
_SHIPPABLE_LICENSE_STATES = frozenset({"declared", "verified"})
_FORBIDDEN_URL_CHARS_RE = re.compile(r"""[\s\x00-\x1f\x7f\\"'<>]""")
_INVALID_PCT_RE = re.compile(r"%(?![0-9A-Fa-f]{2})")
_MAX_URL_DECODE_ROUNDS = 4
_GITHUB_BLOB_PATH_RE = re.compile(
    r"^/[^/]+/[^/]+/blob/([0-9a-f]{40})/(?:[^/]+/)*[^/]+$"
)
_GITHUB_PATH_RE = re.compile(
    r"^/[^/]+/[^/]+/(?:tree|commit)/([0-9a-f]{40})(?:/.*)?$"
    r"|^/[^/]+/[^/]+/blob/([0-9a-f]{40})/(?:[^/]+/)*[^/]+$"
)
_RAW_GITHUB_PATH_RE = re.compile(r"^/[^/]+/[^/]+/([0-9a-f]{40})/(?:[^/]+/)*[^/]+$")
_FORBIDDEN_REF_RE = re.compile(
    r"/(?:tree|blob)/(?:main|master)(?:/|$)|/refs/(?:heads|tags)/",
    re.IGNORECASE,
)
_CHECK_NORMALIZED_SHA = "0" * 40

GENRE_SLUG_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
MAX_SLUG_LEN = 32
RESERVED_PROTO_SLUGS = frozenset(
    {
        "__proto__",
        "constructor",
        "prototype",
        "tostring",
        "valueof",
        "hasownproperty",
    }
)
HOST_NOISE_TAGS = frozenset(
    {
        "cli",
        "wasm",
        "world",
        "html",
        "gopher",
        "gemini",
        "telnet",
        "ssh",
        "terminal-text",
        "semantic-ui",
        "canvas-screen",
        "roc-stdio",
        "roc-web-wasm",
        "roc-world",
        "roc-html",
        "roc-gopher",
        "roc-gemini",
        "roc-telnet",
        "roc-ssh",
    }
)
METADATA_FIELDS = (
    "category",
    "primaryGenre",
    "genres",
    "topics",
    "hosts",
    "tags",
    "playStyle",
    "era",
    "players",
    "mechanics",
    "hasReplayOverlay",
    "hasProgression",
    "graphIntegrated",
    "qualityTier",
    "qualityScore",
    "cabinetIcon",
    "screenshot",
    "demoGif",
    "demoMp4",
    "demoFrames",
    "mediaTiers",
)


def _is_valid_slug(slug: object) -> bool:
    return (
        isinstance(slug, str)
        and 1 <= len(slug) <= MAX_SLUG_LEN
        and bool(GENRE_SLUG_RE.fullmatch(slug))
        and slug.lower() not in RESERVED_PROTO_SLUGS
    )


def _clean_opt_str(value: object) -> str | None:
    if not isinstance(value, str):
        return None
    stripped = value.strip()
    return stripped if stripped else None


_PARSE_SPDX_FN = None


def _validate_spdx_license(value: object, label: str) -> str:
    global _PARSE_SPDX_FN
    if _PARSE_SPDX_FN is None:
        check_licenses_path = (
            Path(__file__).resolve().parent.parent
            / "id"
            / "scripts"
            / "check_licenses.py"
        )
        spec = importlib.util.spec_from_file_location(
            "_id_check_licenses", check_licenses_path
        )
        if spec is None or spec.loader is None:
            raise RuntimeError(
                f"Failed to load check_licenses.py from {check_licenses_path}"
            )
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        _PARSE_SPDX_FN = mod.parse_spdx_expression
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{label} must be a non-empty SPDX expression, got {value!r}")
    cleaned = value.strip()
    try:
        _PARSE_SPDX_FN(cleaned)
    except ValueError as exc:
        raise ValueError(f"{label}: {exc}") from exc
    return cleaned


def resolve_source_commit(repo_root: Path) -> str:
    env_sha = _clean_opt_str(os.environ.get("GITHUB_SHA"))
    if env_sha and SHA40_RE.fullmatch(env_sha):
        return env_sha
    out = subprocess.run(
        ["git", "rev-parse", "HEAD"],
        cwd=str(repo_root),
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()
    if not SHA40_RE.fullmatch(out):
        raise ValueError(
            f"git rev-parse HEAD did not return a 40-char lowercase hex SHA: {out!r}"
        )
    return out


def _has_control_or_format_char(value: str) -> bool:
    return any(
        ord(ch) < 0x20
        or ord(ch) == 0x7F
        or unicodedata.category(ch) in ("Cc", "Cf", "Zl", "Zp")
        for ch in value
    )


def _validate_url_segment_iteratively(raw_seg: str, label: str, url: str) -> None:
    cur = raw_seg
    for _round in range(_MAX_URL_DECODE_ROUNDS + 1):
        if _has_control_or_format_char(cur):
            raise ValueError(
                f"{label} must not contain control or format characters: {url!r}"
            )
        if any(
            ch in ('"', "'", "<", ">") or (ch != " " and ch.isspace()) for ch in cur
        ):
            raise ValueError(
                f"{label} must not contain forbidden delimiter or whitespace characters: {url!r}"
            )
        if cur in (".", "..") or "/" in cur or "\\" in cur:
            raise ValueError(
                f"{label} must not contain dot or encoded separator path segments: {url!r}"
            )
        if "%" not in cur:
            return
        if _INVALID_PCT_RE.search(cur):
            raise ValueError(f"{label} contains invalid percent-encoding: {url!r}")
        try:
            next_val = unquote(cur, errors="strict")
        except UnicodeDecodeError as exc:
            raise ValueError(
                f"{label} contains invalid UTF-8 percent-encoding: {url!r}"
            ) from exc
        if next_val == cur:
            return
        cur = next_val
    raise ValueError(f"{label} contains excessively nested percent-encoding: {url!r}")


def validate_commit_pinned_url(
    url: str,
    expected_sha: str,
    label: str,
    *,
    require_blob: bool = False,
    require_vendor_org: str | None = None,
    require_vendor_repo: str | None = None,
) -> None:
    if not isinstance(expected_sha, str) or not SHA40_RE.fullmatch(expected_sha):
        raise ValueError(
            f"{label} requires a 40-char lowercase hex commit SHA, got {expected_sha!r}"
        )
    if not isinstance(url, str) or not url:
        raise ValueError(f"{label} must be an https:// URL, got {url!r}")
    if _FORBIDDEN_URL_CHARS_RE.search(url) or _has_control_or_format_char(url):
        raise ValueError(f"{label} contains forbidden characters: {url!r}")
    if "?" in url or "#" in url:
        raise ValueError(
            f"{label} must not contain a query string or fragment: {url!r}"
        )
    parsed = urlsplit(url)
    if parsed.scheme.lower() != "https" or not parsed.netloc or not parsed.hostname:
        raise ValueError(
            f"{label} must be an https:// URL with a valid host, got {url!r}"
        )
    if (
        parsed.username is not None
        or parsed.password is not None
        or "@" in parsed.netloc
    ):
        raise ValueError(f"{label} must not contain userinfo: {url!r}")
    if ":" in parsed.netloc:
        raise ValueError(f"{label} must not specify a port: {url!r}")
    host = parsed.hostname.lower()
    if host.endswith(".") or parsed.netloc.lower() != host:
        raise ValueError(
            f"{label} hostname must be canonical without trailing dot or port: {url!r}"
        )
    if parsed.query or parsed.fragment:
        raise ValueError(
            f"{label} must not contain a query string or fragment: {url!r}"
        )
    path = parsed.path
    if "//" in path:
        raise ValueError(f"{label} must not contain empty path segments: {url!r}")
    for seg in path.split("/"):
        _validate_url_segment_iteratively(seg, label, url)
    if _FORBIDDEN_REF_RE.search(path):
        raise ValueError(
            f"{label} must be pinned to a commit SHA, not a branch or tag: {url!r}"
        )
    if require_vendor_org is not None:
        if host not in ("github.com", "www.github.com"):
            raise ValueError(
                f"{label} must be a GitHub URL under /{require_vendor_org}/: {url!r}"
            )
        expected_prefix = (
            f"/{require_vendor_org}/{require_vendor_repo}/"
            if require_vendor_repo is not None
            else f"/{require_vendor_org}/"
        )
        if not path.startswith(expected_prefix):
            raise ValueError(f"{label} must be under {expected_prefix!r}: {url!r}")
    if require_blob:
        if host not in ("github.com", "www.github.com"):
            raise ValueError(
                f"{label} must be a commit-pinned GitHub blob URL: {url!r}"
            )
        blob_match = _GITHUB_BLOB_PATH_RE.fullmatch(path)
        if not blob_match or blob_match.group(1) != expected_sha:
            raise ValueError(
                f"{label} must be a commit-pinned GitHub blob URL with SHA {expected_sha}: {url!r}"
            )
    elif host in ("github.com", "www.github.com"):
        gh_match = _GITHUB_PATH_RE.fullmatch(path)
        embedded = (gh_match.group(1) or gh_match.group(2)) if gh_match else None
        if embedded != expected_sha:
            raise ValueError(
                f"{label} GitHub ref must match 40-char lowercase hex commit SHA {expected_sha}: {url!r}"
            )
    elif host == "raw.githubusercontent.com":
        raw_match = _RAW_GITHUB_PATH_RE.fullmatch(path)
        if not raw_match or raw_match.group(1) != expected_sha:
            raise ValueError(
                f"{label} raw GitHub ref must match 40-char lowercase hex commit SHA {expected_sha}: {url!r}"
            )
    else:
        if expected_sha not in path.split("/"):
            raise ValueError(
                f"{label} must include commit SHA {expected_sha} as a path segment: {url!r}"
            )


def resolve_license_and_provenance(
    manifest: dict, app_dir: Path, repo_root: Path, source_commit: str
) -> dict:
    if not isinstance(source_commit, str) or not SHA40_RE.fullmatch(source_commit):
        raise ValueError(f"invalid source_commit {source_commit!r}")
    app_tbl = manifest.get("app") if isinstance(manifest.get("app"), dict) else {}
    lic_tbl = (
        manifest.get("license") if isinstance(manifest.get("license"), dict) else {}
    )
    src_tbl = manifest.get("source") if isinstance(manifest.get("source"), dict) else {}
    ven_tbl = manifest.get("vendor") if isinstance(manifest.get("vendor"), dict) else {}

    explicit_license = (
        _clean_opt_str(lic_tbl.get("spdx"))
        or _clean_opt_str(lic_tbl.get("license"))
        or _clean_opt_str(app_tbl.get("license"))
        or _clean_opt_str(app_tbl.get("spdx"))
    )
    if explicit_license:
        license_val = _validate_spdx_license(
            explicit_license, f"{app_dir.name}.license"
        )
        license_source = "app-toml"
    else:
        license_val = _validate_spdx_license(
            REPO_DEFAULT_LICENSE, f"{app_dir.name}.license"
        )
        license_source = REPO_DEFAULT_LICENSE_SOURCE

    author_val = (
        _clean_opt_str(lic_tbl.get("author"))
        or _clean_opt_str(app_tbl.get("author"))
        or REPO_DEFAULT_AUTHOR
    )
    copyright_val = (
        _clean_opt_str(lic_tbl.get("copyright"))
        or _clean_opt_str(app_tbl.get("copyright"))
        or REPO_DEFAULT_COPYRIGHT
    )

    source_path = app_dir.resolve().relative_to(repo_root.resolve()).as_posix()
    source_url = f"{REPO_BASE_URL}/tree/{source_commit}/{source_path}"
    validate_commit_pinned_url(source_url, source_commit, f"{app_dir.name}.sourceUrl")

    upstream_url = (
        _clean_opt_str(src_tbl.get("upstream_source_url"))
        or _clean_opt_str(src_tbl.get("upstream_url"))
        or _clean_opt_str(app_tbl.get("upstream_source_url"))
    )
    upstream_rev = _clean_opt_str(src_tbl.get("upstream_revision")) or _clean_opt_str(
        app_tbl.get("upstream_revision")
    )
    vendor_url = (
        _clean_opt_str(ven_tbl.get("vendor_url"))
        or _clean_opt_str(ven_tbl.get("url"))
        or _clean_opt_str(src_tbl.get("vendor_url"))
        or _clean_opt_str(app_tbl.get("vendor_url"))
    )
    vendor_rev = (
        _clean_opt_str(ven_tbl.get("vendor_revision"))
        or _clean_opt_str(ven_tbl.get("revision"))
        or _clean_opt_str(src_tbl.get("vendor_revision"))
        or _clean_opt_str(app_tbl.get("vendor_revision"))
    )

    cart_manifest_path = app_dir / "cartridges" / "manifest.json"
    if cart_manifest_path.is_file():
        cm = json.loads(cart_manifest_path.read_text(encoding="utf-8"))
        if isinstance(cm, dict):
            if not upstream_rev:
                upstream_rev = _clean_opt_str(cm.get("upstreamRevision"))
            if not upstream_url:
                upstream_url = _clean_opt_str(cm.get("upstreamSourceUrl"))
                if not upstream_url:
                    source_repo = _clean_opt_str(cm.get("sourceRepo"))
                    if source_repo and upstream_rev:
                        upstream_url = f"{source_repo.rstrip('/')}/tree/{upstream_rev}"
            if not vendor_rev:
                vendor_rev = _clean_opt_str(cm.get("vendorRevision"))
            if not vendor_url:
                vendor_url = _clean_opt_str(cm.get("vendorUrl"))

    explicit_license_file = (
        _clean_opt_str(lic_tbl.get("license_file"))
        or _clean_opt_str(lic_tbl.get("file"))
        or _clean_opt_str(app_tbl.get("license_file"))
    )
    if explicit_license_file:
        license_file = _validate_safe_rel_path(
            explicit_license_file, f"{app_dir.name}.licenseFile"
        )
    elif license_val == "Apache-2.0":
        license_file = "LICENSE-APACHE-2.0"
    else:
        license_file = "LICENSE-MIT"
    license_url = (
        f"{REPO_BASE_URL}/blob/{source_commit}/{quote(license_file, safe='/')}"
    )
    validate_commit_pinned_url(
        license_url,
        source_commit,
        f"{app_dir.name}.licenseUrl",
        require_blob=True,
    )

    info: dict[str, object] = {
        "license": license_val,
        "licenseFile": license_file,
        "licenseUrl": license_url,
        "licenseSource": license_source,
        "author": author_val,
        "copyright": copyright_val,
        "sourcePath": source_path,
        "sourceCommit": source_commit,
        "sourceUrl": source_url,
    }
    if upstream_url or upstream_rev:
        if not upstream_url or not upstream_rev:
            raise ValueError(
                f"{app_dir.name} must provide both upstreamSourceUrl and upstreamRevision"
            )
        validate_commit_pinned_url(
            upstream_url, upstream_rev, f"{app_dir.name}.upstreamSourceUrl"
        )
        info["upstreamSourceUrl"] = upstream_url
        info["upstreamRevision"] = upstream_rev
    if vendor_url or vendor_rev:
        if not vendor_url or not vendor_rev:
            raise ValueError(
                f"{app_dir.name} must provide both vendorUrl and vendorRevision"
            )
        validate_commit_pinned_url(vendor_url, vendor_rev, f"{app_dir.name}.vendorUrl")
        info["vendorUrl"] = vendor_url
        info["vendorRevision"] = vendor_rev
    return info


def validate_packaged_source_fields(
    existing: object, *, require_license_url: bool = False
) -> None:
    if not isinstance(existing, list) or not existing:
        raise ValueError("packaged.json must be a non-empty JSON array")
    seen_commit: str | None = None
    for idx, row in enumerate(existing):
        if not isinstance(row, dict):
            raise ValueError(f"packaged.json[{idx}] must be an object")
        app_id = row.get("id", f"index-{idx}")
        if "license" in row:
            _validate_spdx_license(
                row.get("license"), f"packaged.json:{app_id}.license"
            )
        commit = row.get("sourceCommit")
        if not isinstance(commit, str) or not SHA40_RE.fullmatch(commit):
            raise ValueError(
                f"packaged.json {app_id} has invalid sourceCommit: {commit!r}"
            )
        if seen_commit is None:
            seen_commit = commit
        elif commit != seen_commit:
            raise ValueError(
                f"packaged.json {app_id} sourceCommit {commit} != {seen_commit}"
            )
        source_path = row.get("sourcePath")
        if not isinstance(source_path, str) or not source_path:
            raise ValueError(f"packaged.json {app_id} missing sourcePath")
        expected_url = f"{REPO_BASE_URL}/tree/{commit}/{source_path}"
        source_url = row.get("sourceUrl")
        if source_url != expected_url:
            raise ValueError(
                f"packaged.json {app_id} sourceUrl {source_url!r} != {expected_url!r}"
            )
        validate_commit_pinned_url(
            source_url, commit, f"packaged.json:{app_id}.sourceUrl"
        )
        if require_license_url or "licenseUrl" in row:
            lic_url = row.get("licenseUrl")
            if not isinstance(lic_url, str) or not lic_url:
                raise ValueError(
                    f"packaged.json {app_id} missing commit-pinned licenseUrl"
                )
            validate_commit_pinned_url(
                lic_url,
                commit,
                f"packaged.json:{app_id}.licenseUrl",
                require_blob=True,
            )
        if "upstreamSourceUrl" in row or "upstreamRevision" in row:
            u_url = row.get("upstreamSourceUrl")
            u_rev = row.get("upstreamRevision")
            if not isinstance(u_url, str) or not isinstance(u_rev, str):
                raise ValueError(
                    f"packaged.json {app_id} invalid upstream source fields"
                )
            validate_commit_pinned_url(
                u_url, u_rev, f"packaged.json:{app_id}.upstreamSourceUrl"
            )
        if "vendorUrl" in row or "vendorRevision" in row:
            v_url = row.get("vendorUrl")
            v_rev = row.get("vendorRevision")
            if not isinstance(v_url, str) or not isinstance(v_rev, str):
                raise ValueError(f"packaged.json {app_id} invalid vendor source fields")
            validate_commit_pinned_url(
                v_url, v_rev, f"packaged.json:{app_id}.vendorUrl"
            )


def normalize_for_check(rows: list[dict]) -> list[dict]:
    normalized = []
    for row in rows:
        copy = dict(row)
        source_path = copy.get("sourcePath", "")
        old_commit = copy.get("sourceCommit")
        copy["sourceCommit"] = _CHECK_NORMALIZED_SHA
        copy["sourceUrl"] = (
            f"{REPO_BASE_URL}/tree/{_CHECK_NORMALIZED_SHA}/{source_path}"
        )
        lic_url = copy.get("licenseUrl")
        if (
            isinstance(lic_url, str)
            and isinstance(old_commit, str)
            and SHA40_RE.fullmatch(old_commit)
        ):
            copy["licenseUrl"] = lic_url.replace(
                f"/blob/{old_commit}/", f"/blob/{_CHECK_NORMALIZED_SHA}/", 1
            )
        normalized.append(copy)
    return normalized


def validate_store_asset_path(
    app_id: str, field: str, raw: object, store_dir: Path
) -> None:
    if not isinstance(raw, str) or not raw:
        raise ValueError(f"invalid {field} for {app_id}: {raw!r}")
    if not raw.startswith("/try/store/") or re.search(r"[\s?#\0\\]", raw):
        raise ValueError(f"unsafe {field} path for {app_id}: {raw!r}")
    parts = raw.split("/")[1:]
    if any(not seg or seg in (".", "..") for seg in parts):
        raise ValueError(f"unsafe {field} path segment for {app_id}: {raw!r}")
    rel = raw[len("/try/store/") :]
    target = store_dir / rel
    if not target.is_file() or target.stat().st_size == 0:
        raise ValueError(f"missing or empty {field} asset for {app_id}: {target}")


def validate_catalog_metadata(
    app_id: str, meta: dict, icon_dir: Path, store_dir: Path | None = None
) -> None:
    if not meta:
        raise ValueError(f"missing app-metadata.json entry for {app_id}")
    genres = meta.get("genres")
    if not isinstance(genres, list) or not genres:
        raise ValueError(f"missing or empty genres for {app_id}")
    if len(genres) > 8:
        raise ValueError(f"too many genres ({len(genres)}) for {app_id}")
    seen: set[str] = set()
    for slug in genres:
        if not _is_valid_slug(slug):
            raise ValueError(f"invalid genre slug {slug!r} for {app_id}")
        if slug in seen:
            raise ValueError(f"duplicate genre slug {slug!r} for {app_id}")
        seen.add(slug)
    primary = meta.get("primaryGenre")
    if not _is_valid_slug(primary):
        raise ValueError(f"missing or invalid primaryGenre {primary!r} for {app_id}")
    if primary != genres[0]:
        raise ValueError(
            f"primaryGenre {primary!r} != genres[0] {genres[0]!r} for {app_id}"
        )
    for field, max_items in (
        ("topics", 8),
        ("hosts", 16),
        ("tags", 32),
        ("mechanics", 16),
    ):
        if field in meta and meta[field] is not None:
            values = meta[field]
            if not isinstance(values, list):
                raise ValueError(f"invalid {field} list for {app_id}")
            if len(values) > max_items:
                raise ValueError(f"too many {field} ({len(values)}) for {app_id}")
            seen_vals: set[str] = set()
            for slug in values:
                if not _is_valid_slug(slug):
                    raise ValueError(f"invalid {field} slug {slug!r} for {app_id}")
                if slug in seen_vals:
                    raise ValueError(f"duplicate {field} slug {slug!r} for {app_id}")
                if field in ("tags", "mechanics") and slug in HOST_NOISE_TAGS:
                    raise ValueError(
                        f"host noise slug {slug!r} not allowed in {field} for {app_id}"
                    )
                seen_vals.add(slug)
    if meta.get("category") in ("utility", "tool"):
        topics = meta.get("topics")
        if not isinstance(topics, list) or not topics:
            raise ValueError(
                f"utility/tool entry must declare at least one topic for {app_id}"
            )
    icon_file = icon_dir / f"{app_id}.svg"
    if icon_dir.is_dir() and not icon_file.is_file():
        raise ValueError(f"missing cabinet icon SVG for {app_id}: {icon_file}")
    genre_icon_file = icon_dir / "genres" / f"{primary}.svg"
    if icon_dir.is_dir() and not genre_icon_file.is_file():
        raise ValueError(
            f"missing genre fallback SVG for {app_id} ({primary}): {genre_icon_file}"
        )
    resolved_store_dir = store_dir if store_dir is not None else icon_dir.parent
    if resolved_store_dir.is_dir():
        for field in ("cabinetIcon", "screenshot", "image"):
            val = meta.get(field)
            if val is None or val == "":
                continue
            if isinstance(val, str) and val.startswith("/try/store/"):
                validate_store_asset_path(app_id, field, val, resolved_store_dir)
            elif field != "image":
                validate_store_asset_path(app_id, field, val, resolved_store_dir)
    for sha_field in ("sbomSha256", "buildSha256"):
        val = meta.get(sha_field)
        if val is not None and (
            not isinstance(val, str) or not re.fullmatch(r"[0-9a-f]{64}", val)
        ):
            raise ValueError(f"invalid {sha_field} for {app_id}: {val!r}")
    pgid = meta.get("provenanceGraphId")
    if pgid is not None and (
        not isinstance(pgid, str)
        or not re.fullmatch(r"content/raw-blake3-256\.[0-9a-f]{64}", pgid)
    ):
        raise ValueError(f"invalid provenanceGraphId for {app_id}: {pgid!r}")
    att = meta.get("attestationDigest")
    if att is not None and (
        not isinstance(att, str) or not re.fullmatch(r"sha256:[0-9a-f]{64}", att)
    ):
        raise ValueError(f"invalid attestationDigest for {app_id}: {att!r}")


def run_support(id_root: Path) -> dict:
    """Derive replay, purity and command facts from app sources with the shared matrix.

    Oracle: `roc-kit.py matrix`, the same source test/store-discovery.test.mjs
    compares against, so a new challenge seed or command cannot leave a stale copy behind.
    """
    out = subprocess.run(
        [sys.executable, "-I", str(id_root / "scripts/roc-kit.py"), "matrix", "--json"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    matrix = json.loads(out)
    if matrix["errors"]:
        raise ValueError(f"roc-kit matrix errors: {matrix['errors']}")
    apps = sorted(matrix["apps"], key=lambda row: row["id"])

    def having(field: str) -> list[str]:
        return [a["id"] for a in apps if a["run_replay_support"][field]]

    kinds: dict[str, list[str]] = {}
    for a in apps:
        support = a["run_replay_support"]
        if support["has_app_result"]:
            kinds.setdefault(support["result_kind"], []).append(a["id"])
    if None in kinds:
        raise ValueError(f"app_result without a result_kind: {kinds[None]}")
    return {
        "hasSeed": having("has_seed"),
        "hasSettings": having("has_settings"),
        "hasPauseNextTick": having("has_pause_next_tick"),
        "impure": [a["id"] for a in apps if a["hosts"]["world"]["purity"] == "impure"],
        "unsetPurity": [a["id"] for a in apps if a["hosts"]["world"]["purity"] is None],
        "resultKind": dict(sorted(kinds.items())),
        "lineModeOff": [
            a["id"] for a in apps if a["hosts"]["stdio"]["line_mode"] is False
        ],
        "cliCommands": {
            a["id"]: a["hosts"]["stdio"]["cli_commands"]
            for a in apps
            if a["hosts"]["stdio"]["cli_commands"]
        },
    }


_REPO_SLUG_RE = re.compile(r"^[A-Za-z0-9._-]+$")


def _validate_repo_slug(value: str, label: str) -> str:
    cleaned = value.strip() if isinstance(value, str) else ""
    if not cleaned or not _REPO_SLUG_RE.fullmatch(cleaned) or cleaned in (".", ".."):
        raise ValueError(f"Invalid {label} slug: {value!r}")
    return cleaned


def _validate_dt_repo_url(raw_url: str) -> dict:
    if "\\" in raw_url:
        raise ValueError(f"dt_repo_url must not contain backslashes: {raw_url!r}")
    cleaned = raw_url.strip()
    if not cleaned or _FORBIDDEN_URL_CHARS_RE.search(cleaned):
        raise ValueError(f"Invalid dt_repo_url: {raw_url!r}")
    parts = urlsplit(cleaned)
    if (
        parts.scheme != "https"
        or not parts.hostname
        or parts.username
        or parts.password
    ):
        raise ValueError(
            f"dt_repo_url must be a clean https:// URL without credentials: {raw_url!r}"
        )
    for seg in parts.path.split("/"):
        dec1 = unquote(seg)
        dec2 = unquote(dec1)
        for candidate in (seg, dec1, dec2):
            if (
                candidate in (".", "..")
                or "/" in candidate
                or "\\" in candidate
                or any(ord(c) < 0x20 or ord(c) == 0x7F for c in candidate)
            ):
                raise ValueError(
                    f"dt_repo_url must not contain dot-segment or encoded-separator path traversal: {raw_url!r}"
                )
    normalized = cleaned.rstrip("/")
    segments = [seg for seg in parts.path.split("/") if seg]
    org = _validate_repo_slug(
        segments[0] if len(segments) >= 2 else REPO_ORG, "dt_repo.org"
    )
    raw_repo = (
        segments[1][:-4]
        if len(segments) >= 2 and segments[1].endswith(".git")
        else (segments[1] if len(segments) >= 2 else REPO_NAME)
    )
    repo = _validate_repo_slug(raw_repo, "dt_repo.repo")
    return {
        "schema": "id.dt-repo/v1",
        "url": normalized,
        "org": org,
        "repo": repo,
        "host": parts.hostname.lower(),
        "provider": DEFAULT_DT_REPO_PROVIDER,
    }


def build_catalog_provenance(
    dt_repo_url: str | None = None,
    *,
    repo_root: Path | None = None,
    source_commit: str | None = None,
) -> dict:
    """Build stdlib-only repo-level license and Repo/GitHubRepo/DtRepo/GitCommit provenance."""
    resolved_root = (
        repo_root
        if repo_root is not None
        else Path(__file__).resolve().parent.parent.parent
    )
    commit = (
        source_commit
        if source_commit is not None
        else resolve_source_commit(resolved_root)
    )
    if not isinstance(commit, str) or not SHA40_RE.fullmatch(commit):
        raise ValueError(
            f"source_commit must be a 40-char lowercase hex SHA, got {commit!r}"
        )

    license_files = []
    spdx_ids = []
    for rel_path, spdx_id in REPO_LICENSE_FILES:
        file_path = resolved_root / rel_path
        if not file_path.is_file():
            continue
        raw = file_path.read_bytes()
        license_files.append(
            {
                "schema": "id.license-file/v1",
                "path": rel_path,
                "spdxId": spdx_id,
                "size": len(raw),
                "sha256": hashlib.sha256(raw).hexdigest(),
            }
        )
        if spdx_id not in spdx_ids:
            spdx_ids.append(spdx_id)

    effective_dt_url = (
        dt_repo_url
        if dt_repo_url is not None
        else _clean_opt_str(os.environ.get("DT_REPO_URL"))
    )
    dt_repo = _validate_dt_repo_url(effective_dt_url) if effective_dt_url else None

    links = [
        {"from": "repo", "relation": "github-repo", "to": "githubRepo"},
        {"from": "gitCommit", "relation": "in-repo", "to": "githubRepo"},
        {"from": "gitCommit", "relation": "commit-of", "to": "repo"},
    ]
    if dt_repo is not None:
        links.append({"from": "repo", "relation": "dt-repo", "to": "dtRepo"})
        links.append({"from": "gitCommit", "relation": "in-dt-repo", "to": "dtRepo"})
    for lf in license_files:
        links.append(
            {
                "from": f"licenseFile:{lf['sha256']}",
                "relation": "spdx-license",
                "to": f"spdx:{lf['spdxId']}",
                "note": lf["path"],
            }
        )

    provenance = {
        "schema": "id.catalog-provenance/v1",
        "spdxExpression": REPO_DEFAULT_LICENSE,
        "spdxIds": spdx_ids,
        "licenseFiles": license_files,
        "repo": {
            "schema": "id.repo/v1",
            "fullName": REPO_FULL_NAME,
            "org": REPO_ORG,
            "name": REPO_NAME,
        },
        "githubRepo": {
            "schema": "id.github-repo/v1",
            "url": REPO_BASE_URL,
            "org": REPO_ORG,
            "repo": REPO_NAME,
            "host": "github.com",
        },
        "gitCommit": {
            "schema": "id.git-commit/v1",
            "sha": commit,
            "url": f"{REPO_BASE_URL}/commit/{commit}",
            "repoFullName": REPO_FULL_NAME,
        },
        "links": links,
    }
    if dt_repo is not None:
        provenance["dtRepo"] = dt_repo
    return provenance


def _validate_safe_rel_path(raw: object, label: str) -> str:
    if not isinstance(raw, str) or not raw or raw != raw.strip():
        raise ValueError(
            f"{label} must be a non-empty relative POSIX path, got {raw!r}"
        )
    if (
        raw.startswith("/")
        or "\\" in raw
        or re.match(r"^[A-Za-z]:", raw)
        or any(ord(c) < 0x20 or ord(c) == 0x7F for c in raw)
    ):
        raise ValueError(f"{label} must be a clean relative POSIX path: {raw!r}")
    parts = raw.split("/")
    for seg in parts:
        if (
            not seg
            or seg != seg.strip()
            or seg in (".", "..")
            or re.match(r"^[A-Za-z]:", seg)
        ):
            raise ValueError(f"{label} contains unsafe path segment: {raw!r}")
        decoded = seg
        for _ in range(2):
            decoded = unquote(decoded)
            if (
                not decoded
                or decoded != decoded.strip()
                or decoded.strip() in ("", ".", "..")
                or "/" in decoded
                or "\\" in decoded
                or re.match(r"^[A-Za-z]:", decoded)
                or any(ord(c) < 0x20 or ord(c) == 0x7F for c in decoded)
            ):
                raise ValueError(
                    f"{label} contains unsafe encoded path segment: {raw!r}"
                )
    decoded_whole = raw
    for _ in range(2):
        decoded_whole = unquote(decoded_whole)
        if (
            not decoded_whole
            or decoded_whole != decoded_whole.strip()
            or decoded_whole.startswith("/")
            or "\\" in decoded_whole
            or re.match(r"^[A-Za-z]:", decoded_whole)
            or any(ord(c) < 0x20 or ord(c) == 0x7F for c in decoded_whole)
        ):
            raise ValueError(f"{label} contains unsafe encoded path: {raw!r}")
    return raw


def validate_vendored_cartridges_index(
    doc: object, *, require_license_url: bool = False
) -> None:
    if not isinstance(doc, dict):
        raise ValueError("vendored-cartridges.json must be a JSON object")
    if doc.get("schema") != VENDORED_CARTRIDGES_SCHEMA:
        raise ValueError(
            f"vendored-cartridges.json schema must be {VENDORED_CARTRIDGES_SCHEMA!r}, got {doc.get('schema')!r}"
        )
    vendor_org = doc.get("vendorOrg")
    if not isinstance(vendor_org, str) or not vendor_org.strip():
        raise ValueError(
            "vendored-cartridges.json vendorOrg must be a non-empty string"
        )
    for int_field in (
        "sourceCount",
        "cartridgeSourceCount",
        "vmCount",
        "totalCartridges",
    ):
        val = doc.get(int_field)
        if isinstance(val, bool) or not isinstance(val, int) or val < 0:
            raise ValueError(
                f"vendored-cartridges.json {int_field} must be a non-negative int"
            )
    if doc["cartridgeSourceCount"] > doc["sourceCount"]:
        raise ValueError("vendored-cartridges.json cartridgeSourceCount > sourceCount")
    counts_by_system = doc.get("countsBySystem")
    if not isinstance(counts_by_system, dict):
        raise ValueError("vendored-cartridges.json countsBySystem must be an object")
    for sys_key, sys_cnt in counts_by_system.items():
        if (
            not isinstance(sys_key, str)
            or isinstance(sys_cnt, bool)
            or not isinstance(sys_cnt, int)
            or sys_cnt < 0
        ):
            raise ValueError(
                f"vendored-cartridges.json countsBySystem[{sys_key!r}] must be a non-negative int"
            )
    cartridges = doc.get("cartridges")
    if not isinstance(cartridges, list):
        raise ValueError("vendored-cartridges.json cartridges must be an array")
    if doc["totalCartridges"] != len(cartridges):
        raise ValueError(
            f"vendored-cartridges.json totalCartridges ({doc['totalCartridges']}) != len(cartridges) ({len(cartridges)})"
        )

    seen_ids: set[str] = set()
    seen_sys_sha: dict[tuple[str, str], str] = {}
    computed_counts: dict[str, int] = {}
    for idx, row in enumerate(cartridges):
        if not isinstance(row, dict):
            raise ValueError(
                f"vendored-cartridges.json cartridges[{idx}] must be an object"
            )
        cid = row.get("cartridgeId")
        if not isinstance(cid, str) or not _VENDORED_CARTRIDGE_ID_RE.fullmatch(cid):
            raise ValueError(
                f"vendored-cartridges.json cartridges[{idx}] invalid cartridgeId: {cid!r}"
            )
        if cid in seen_ids:
            raise ValueError(f"vendored-cartridges.json duplicate cartridgeId: {cid!r}")
        seen_ids.add(cid)

        system_id = row.get("systemId")
        expected_sys = cid.split("/", 1)[0]
        if not isinstance(system_id, str) or system_id != expected_sys:
            raise ValueError(
                f"vendored-cartridges.json {cid}: systemId {system_id!r} != {expected_sys!r}"
            )
        computed_counts[system_id] = computed_counts.get(system_id, 0) + 1

        title = row.get("title")
        if not isinstance(title, str) or not title.strip():
            raise ValueError(
                f"vendored-cartridges.json {cid}: title must be non-empty string"
            )
        if not isinstance(row.get("author"), str):
            raise ValueError(f"vendored-cartridges.json {cid}: author must be a string")

        _validate_spdx_license(row.get("spdx"), f"vendored-cartridges.json:{cid}.spdx")
        _validate_safe_rel_path(
            row.get("licenseFile"), f"vendored-cartridges.json:{cid}.licenseFile"
        )

        lic_state = row.get("licenseState")
        if lic_state not in _SHIPPABLE_LICENSE_STATES:
            raise ValueError(
                f"vendored-cartridges.json {cid}: licenseState {lic_state!r} is not shippable"
            )

        source_id = row.get("sourceId")
        if not isinstance(source_id, str) or not source_id.strip():
            raise ValueError(
                f"vendored-cartridges.json {cid}: sourceId must be non-empty string"
            )

        up_rev = row.get("upstreamRevision")
        ven_rev = row.get("vendorRevision")
        if not isinstance(up_rev, str) or not SHA40_RE.fullmatch(up_rev):
            raise ValueError(
                f"vendored-cartridges.json {cid}: invalid upstreamRevision {up_rev!r}"
            )
        if not isinstance(ven_rev, str) or not SHA40_RE.fullmatch(ven_rev):
            raise ValueError(
                f"vendored-cartridges.json {cid}: invalid vendorRevision {ven_rev!r}"
            )
        validate_commit_pinned_url(
            row.get("upstreamUrl"),
            up_rev,
            f"vendored-cartridges.json:{cid}.upstreamUrl",
        )
        if source_id.startswith("first-party-"):
            validate_commit_pinned_url(
                row.get("vendorUrl"),
                ven_rev,
                f"vendored-cartridges.json:{cid}.vendorUrl",
                require_vendor_org=REPO_ORG,
                require_vendor_repo=REPO_NAME,
            )
        else:
            validate_commit_pinned_url(
                row.get("vendorUrl"),
                ven_rev,
                f"vendored-cartridges.json:{cid}.vendorUrl",
                require_vendor_org="developing-today-vendored",
            )
        if require_license_url or "licenseUrl" in row:
            lic_url = row.get("licenseUrl")
            if not isinstance(lic_url, str) or not lic_url:
                raise ValueError(
                    f"vendored-cartridges.json {cid}: missing commit-pinned licenseUrl"
                )
            validate_commit_pinned_url(
                lic_url,
                up_rev,
                f"vendored-cartridges.json:{cid}.licenseUrl",
                require_blob=True,
            )

        if not isinstance(row.get("mirrored"), bool):
            raise ValueError(
                f"vendored-cartridges.json {cid}: mirrored must be boolean"
            )

        sha256 = row.get("sha256")
        if not isinstance(sha256, str) or not SHA64_RE.fullmatch(sha256):
            raise ValueError(
                f"vendored-cartridges.json {cid}: sha256 must be 64-char lowercase hex"
            )
        sys_sha_key = (system_id, sha256)
        if sys_sha_key in seen_sys_sha:
            raise ValueError(
                f"vendored-cartridges.json duplicate (systemId, sha256) for {cid!r}: "
                f"matches {seen_sys_sha[sys_sha_key]!r} ({sha256})"
            )
        seen_sys_sha[sys_sha_key] = cid

        if "duplicateSources" in row:
            dup_sources = row.get("duplicateSources")
            if (
                not isinstance(dup_sources, list)
                or not dup_sources
                or not all(isinstance(s, str) and s.strip() for s in dup_sources)
            ):
                raise ValueError(
                    f"vendored-cartridges.json {cid}: duplicateSources must be a non-empty array of strings"
                )
            self_ref = f"{source_id}:{cid}"
            if self_ref in dup_sources:
                raise ValueError(
                    f"vendored-cartridges.json {cid}: duplicateSources must not reference itself ({self_ref!r})"
                )
            if len(dup_sources) != len(set(dup_sources)):
                raise ValueError(
                    f"vendored-cartridges.json {cid}: duplicateSources must not contain duplicate entries"
                )

        rel_path = _validate_safe_rel_path(
            row.get("relPath"), f"vendored-cartridges.json:{cid}.relPath"
        )
        expected_ext = PurePosixPath(rel_path).suffix.lower()
        ext = row.get("ext")
        if not isinstance(ext, str) or ext != ext.strip() or ext != expected_ext:
            raise ValueError(
                f"vendored-cartridges.json {cid}: ext {ext!r} != expected {expected_ext!r}"
            )
        expected_kind = classify_cartridge_artifact_kind(system_id, rel_path, ext)
        artifact_kind = row.get("artifactKind")
        if artifact_kind not in VALID_ARTIFACT_KINDS or artifact_kind != expected_kind:
            raise ValueError(
                f"vendored-cartridges.json {cid}: artifactKind {artifact_kind!r} != expected {expected_kind!r}"
            )

    expected_counts = dict(sorted(computed_counts.items()))
    if counts_by_system != expected_counts:
        raise ValueError(
            f"vendored-cartridges.json countsBySystem mismatch: {counts_by_system!r} != {expected_counts!r}"
        )
    if doc["vmCount"] != len(expected_counts):
        raise ValueError(
            f"vendored-cartridges.json vmCount ({doc['vmCount']}) != {len(expected_counts)}"
        )


VALID_ARTIFACT_KINDS = frozenset(
    {
        "playable-binary",
        "playable-source",
        "non-rom-build-or-doc",
    }
)

PLAYABLE_BINARY_EXTS: dict[str, frozenset[str]] = {
    "chip8": frozenset({".ch8"}),
    "superchip": frozenset({".ch8"}),
    "xochip": frozenset({".ch8"}),
    "gb": frozenset({".gb"}),
    "gbc": frozenset({".gb", ".gbc"}),
    "gba": frozenset({".gba"}),
    "nes": frozenset({".nes"}),
    "snes": frozenset({".sfc", ".smc"}),
    "genesis": frozenset({".bin", ".md", ".gen", ".smd"}),
    "n64": frozenset({".z64", ".n64", ".v64"}),
    "psx": frozenset({".exe", ".ps-exe", ".cue", ".bin"}),
    "dos": frozenset({".com", ".exe"}),
    "wasm4": frozenset({".wasm"}),
    "pico8": frozenset({".p8", ".p8.png"}),
    "liko12": frozenset({".lk12"}),
    "lowres-nx": frozenset({".nx"}),
    "uxn": frozenset({".rom"}),
    "tic80": frozenset({".tic"}),
    "pyxel": frozenset({".pyxapp"}),
    "glulx": frozenset({".ulx", ".gblorb"}),
    "zmachine": frozenset({".z3", ".z4", ".z5", ".z8", ".zblorb"}),
    "zzt": frozenset({".zzt"}),
    "vircon32": frozenset({".v32"}),
    "microw8": frozenset({".uw8"}),
    "makecode-arcade": frozenset({".mkcd", ".uf2", ".png"}),
}

PLAYABLE_SOURCE_EXTS: dict[str, frozenset[str]] = {
    "pyxel": frozenset({".py"}),
    "tic80": frozenset({".lua"}),
}


_MARKDOWN_DOC_DIRS = frozenset(
    {
        "doc",
        "docs",
        "documentation",
        ".github",
    }
)

_MARKDOWN_DOC_STEMS = frozenset(
    {
        "readme",
        "changelog",
        "changes",
        "contributing",
        "license",
        "copying",
        "notes",
        "build",
        "todo",
        "history",
        "authors",
        "credits",
        "install",
        "usage",
        "guide",
        "manual",
        "faq",
        "security",
        "code_of_conduct",
    }
)


def _is_markdown_doc_path(rel_path: str) -> bool:
    p = PurePosixPath(rel_path)
    if p.suffix.lower() != ".md":
        return False
    # Any .md inside a docs/documentation/.github directory is documentation, not a Mega Drive ROM.
    if any(part.lower() in _MARKDOWN_DOC_DIRS for part in p.parts[:-1]):
        return True
    stem = p.stem
    if stem.lower() in _MARKDOWN_DOC_STEMS:
        return True
    # All-uppercase ASCII stems like BUILD.md, NOTES.md, ARCHITECTURE.md are Markdown docs.
    if any(ch.isalpha() for ch in stem) and stem == stem.upper():
        return True
    return False


def classify_cartridge_artifact_kind(system_id: str, rel_path: str, ext: str) -> str:
    """Classify a vendored cartridge entry honestly without counting build/doc files as ROMs."""
    base = PurePosixPath(rel_path).name.lower()
    if base in ("makefile", "cmakelists.txt", "readme", "readme.md", "license"):
        return "non-rom-build-or-doc"
    ext_l = ext.lower()
    if system_id == "genesis" and ext_l == ".md" and _is_markdown_doc_path(rel_path):
        return "non-rom-build-or-doc"
    if ext_l in PLAYABLE_BINARY_EXTS.get(system_id, frozenset()):
        return "playable-binary"
    if ext_l in PLAYABLE_SOURCE_EXTS.get(system_id, frozenset()):
        return "playable-source"
    return "non-rom-build-or-doc"


def _extract_github_owner_repo(
    src_cfg: dict, upstream_url: str, source_id: str
) -> tuple[str, str]:
    owner = _clean_opt_str(src_cfg.get("upstreamOwner"))
    repo = _clean_opt_str(src_cfg.get("upstreamRepo"))
    if owner and repo:
        return owner, repo
    parsed = urlsplit(upstream_url)
    parts = [p for p in parsed.path.split("/") if p]
    if len(parts) >= 2:
        return parts[0], parts[1]
    raise ValueError(
        f"Cannot determine GitHub owner/repo for source {source_id!r} ({upstream_url!r})"
    )


def normalize_vendored_for_check(doc: dict) -> dict:
    copy = dict(doc)
    normalized_carts = []
    for row in doc.get("cartridges") or []:
        rcopy = dict(row)
        if str(rcopy.get("sourceId", "")).startswith("first-party-"):
            old_up = rcopy.get("upstreamRevision")
            old_ven = rcopy.get("vendorRevision")
            rcopy["upstreamRevision"] = _CHECK_NORMALIZED_SHA
            rcopy["vendorRevision"] = _CHECK_NORMALIZED_SHA
            if isinstance(old_up, str) and SHA40_RE.fullmatch(old_up):
                for field in ("upstreamUrl", "licenseUrl"):
                    val = rcopy.get(field)
                    if isinstance(val, str):
                        rcopy[field] = val.replace(
                            f"/blob/{old_up}/", f"/blob/{_CHECK_NORMALIZED_SHA}/", 1
                        )
            if isinstance(old_ven, str) and SHA40_RE.fullmatch(old_ven):
                val = rcopy.get("vendorUrl")
                if isinstance(val, str):
                    rcopy["vendorUrl"] = val.replace(
                        f"/blob/{old_ven}/", f"/blob/{_CHECK_NORMALIZED_SHA}/", 1
                    )
        normalized_carts.append(rcopy)
    copy["cartridges"] = normalized_carts
    return copy


def build_vendored_cartridges_index(
    repo_root: Path, *, source_commit: str | None = None
) -> dict:
    """Build deterministic vendored cartridge catalog index from vendor_lock.json + vendor_sources.json + starter-cartridges."""
    lock_path = repo_root / "pkgs/id/scripts/vendor_lock.json"
    sources_path = repo_root / "pkgs/id/scripts/vendor_sources.json"
    lock_doc = json.loads(lock_path.read_text(encoding="utf-8"))
    sources_doc = json.loads(sources_path.read_text(encoding="utf-8"))

    if not isinstance(lock_doc, dict) or not isinstance(lock_doc.get("sources"), dict):
        raise ValueError(f"Invalid vendor_lock.json at {lock_path}")
    if not isinstance(sources_doc, dict) or not isinstance(
        sources_doc.get("sources"), list
    ):
        raise ValueError(f"Invalid vendor_sources.json at {sources_path}")

    sources_by_id = {
        s["id"]: s
        for s in sources_doc["sources"]
        if isinstance(s, dict) and isinstance(s.get("id"), str)
    }
    lock_sources = lock_doc["sources"]
    source_count = len(lock_sources)
    cartridge_source_count = sum(
        1
        for rec in lock_sources.values()
        if isinstance(rec, dict) and rec.get("kind") == "cartridge"
    )

    raw_cartridges: list[dict[str, object]] = []
    for source_id in sorted(lock_sources.keys()):
        rec = lock_sources[source_id]
        if not isinstance(rec, dict) or rec.get("kind") == "vm":
            continue
        src_cfg = sources_by_id.get(source_id)
        if not isinstance(src_cfg, dict):
            raise ValueError(
                f"vendor_lock.json source {source_id!r} missing from vendor_sources.json"
            )
        license_file = _validate_safe_rel_path(
            src_cfg.get("licenseFile"), f"{source_id}.licenseFile"
        )
        up_rev = rec.get("upstreamRevision", "")
        ven_rev = rec.get("vendorRevision", "")
        mirrored = bool(rec.get("mirrored", False))
        src_license_state = rec.get("licenseState") or "declared"

        for c in rec.get("cartridges") or []:
            cid = c["cartridgeId"]
            sys_id = cid.split("/", 1)[0] if "/" in cid else rec["systemId"]
            rel_path = _validate_safe_rel_path(c.get("path"), f"{cid}.relPath")
            ext = PurePosixPath(rel_path).suffix.lower()
            owner, repo_name = _extract_github_owner_repo(
                src_cfg, str(c["upstreamUrl"]), source_id
            )
            license_url = (
                f"https://github.com/{owner}/{repo_name}/blob/"
                f"{up_rev}/{quote(license_file, safe='/')}"
            )
            row: dict[str, object] = {
                "cartridgeId": cid,
                "systemId": sys_id,
                "title": str(c.get("title") or "").strip(),
                "author": str(c.get("author") or ""),
                "spdx": _validate_spdx_license(c.get("spdx"), f"{cid}.spdx"),
                "licenseFile": license_file,
                "licenseUrl": license_url,
                "licenseState": str(c.get("licenseState") or src_license_state),
                "upstreamRevision": up_rev,
                "upstreamUrl": c["upstreamUrl"],
                "vendorRevision": ven_rev,
                "vendorUrl": c["vendorUrl"],
                "mirrored": mirrored,
                "sourceId": source_id,
                "sha256": c["sha256"],
                "relPath": rel_path,
                "ext": ext,
                "artifactKind": classify_cartridge_artifact_kind(sys_id, rel_path, ext),
            }
            raw_cartridges.append(row)

    # Also include first-party original MIT OR Apache-2.0 starter cartridges when present.
    starter_manifest_path = (
        repo_root / "pkgs/id-explorer/platforms/starter-cartridges/manifest.json"
    )
    if starter_manifest_path.is_file():
        starter_doc = json.loads(starter_manifest_path.read_text(encoding="utf-8"))
        starter_entries = starter_doc.get("cartridges") or []
        if starter_entries:
            repo_commit = (
                source_commit
                if source_commit is not None
                else resolve_source_commit(repo_root)
            )
            starter_source_ids: set[str] = set()
            for entry in starter_entries:
                cid = str(entry["cartridgeId"])
                sys_id = str(entry["systemId"])
                rel_path = _validate_safe_rel_path(entry["relPath"], f"{cid}.relPath")
                cart_file = repo_root / rel_path
                if not cart_file.is_file():
                    raise ValueError(
                        f"Missing first-party starter cartridge binary for {cid}: {cart_file}"
                    )
                raw_bytes = cart_file.read_bytes()
                actual_sha = hashlib.sha256(raw_bytes).hexdigest()
                if actual_sha != entry["sha256"]:
                    raise ValueError(
                        f"First-party starter cartridge {cid} sha256 mismatch: {actual_sha} != {entry['sha256']}"
                    )
                if len(raw_bytes) != int(entry["sizeBytes"]):
                    raise ValueError(
                        f"First-party starter cartridge {cid} sizeBytes mismatch: {len(raw_bytes)} != {entry['sizeBytes']}"
                    )
                license_file = _validate_safe_rel_path(
                    entry.get("licenseFile")
                    or starter_doc.get("licenseFile")
                    or "LICENSE-MIT",
                    f"{cid}.licenseFile",
                )
                spdx = _validate_spdx_license(
                    entry.get("license")
                    or starter_doc.get("license")
                    or REPO_DEFAULT_LICENSE,
                    f"{cid}.spdx",
                )
                starter_source_id = f"first-party-{sys_id}-starters"
                starter_source_ids.add(starter_source_id)
                cart_blob_url = (
                    f"{REPO_BASE_URL}/blob/{repo_commit}/{quote(rel_path, safe='/')}"
                )
                lic_blob_url = f"{REPO_BASE_URL}/blob/{repo_commit}/{quote(license_file, safe='/')}"
                raw_cartridges.append(
                    {
                        "cartridgeId": cid,
                        "systemId": sys_id,
                        "title": str(entry.get("title") or "").strip(),
                        "author": str(
                            entry.get("author")
                            or starter_doc.get("author")
                            or REPO_DEFAULT_AUTHOR
                        ),
                        "spdx": spdx,
                        "licenseFile": license_file,
                        "licenseUrl": lic_blob_url,
                        "licenseState": "verified",
                        "upstreamRevision": repo_commit,
                        "upstreamUrl": cart_blob_url,
                        "vendorRevision": repo_commit,
                        "vendorUrl": cart_blob_url,
                        "mirrored": True,
                        "sourceId": starter_source_id,
                        "sha256": actual_sha,
                        "sizeBytes": len(raw_bytes),
                        "relPath": rel_path,
                        "ext": PurePosixPath(rel_path).suffix.lower(),
                        "artifactKind": classify_cartridge_artifact_kind(
                            sys_id, rel_path, PurePosixPath(rel_path).suffix.lower()
                        ),
                    }
                )
            source_count += len(starter_source_ids)
            cartridge_source_count += len(starter_source_ids)

    # Deduplicate exact-byte (systemId, sha256) entries deterministically:
    # prefer mirrored copies first, then lexicographically first cartridgeId.
    raw_cartridges.sort(
        key=lambda r: (
            str(r["systemId"]),
            0 if r["mirrored"] else 1,
            str(r["cartridgeId"]),
        )
    )
    canonical_by_key: dict[tuple[str, str], dict[str, object]] = {}
    dup_sources_by_key: dict[tuple[str, str], list[str]] = {}
    for row in raw_cartridges:
        dedup_key = (str(row["systemId"]), str(row["sha256"]))
        if dedup_key not in canonical_by_key:
            canonical_by_key[dedup_key] = row
        else:
            dup_ref = f"{row['sourceId']}:{row['cartridgeId']}"
            dup_sources_by_key.setdefault(dedup_key, []).append(dup_ref)

    cartridges: list[dict[str, object]] = []
    counts: dict[str, int] = {}
    for dedup_key, row in canonical_by_key.items():
        dups = dup_sources_by_key.get(dedup_key)
        if dups:
            row["duplicateSources"] = sorted(set(dups))
        cartridges.append(row)
        sys_id = str(row["systemId"])
        counts[sys_id] = counts.get(sys_id, 0) + 1

    cartridges.sort(key=lambda r: (str(r["systemId"]), str(r["cartridgeId"])))
    counts_by_system = dict(sorted(counts.items()))
    doc = {
        "schema": VENDORED_CARTRIDGES_SCHEMA,
        "generatedBy": "pkgs/id-explorer/catalog.py",
        "vendorOrg": lock_doc.get("vendorOrg", ""),
        "sourceCount": source_count,
        "cartridgeSourceCount": cartridge_source_count,
        "vmCount": len(counts_by_system),
        "totalCartridges": len(cartridges),
        "countsBySystem": counts_by_system,
        "cartridges": cartridges,
    }
    validate_vendored_cartridges_index(doc, require_license_url=True)
    return doc


def main(argv: list[str] | None = None) -> int:
    root = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", action="store_true")
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--write-vendored-cartridges", action="store_true")
    mode.add_argument("--provenance-json", action="store_true")
    parser.add_argument("--dt-repo-url", default=None)
    args = parser.parse_args(argv)

    if args.dt_repo_url is not None:
        if not args.provenance_json:
            parser.error("--dt-repo-url is only valid with --provenance-json")
        if not args.dt_repo_url.strip():
            parser.error("--dt-repo-url requires a non-empty https:// URL")
        try:
            _validate_dt_repo_url(args.dt_repo_url)
        except ValueError as exc:
            parser.error(str(exc))

    repo_root = root.parent.parent
    vendored_out = root / "src/vendored-cartridges.json"

    if args.write_vendored_cartridges:
        vendored_doc = build_vendored_cartridges_index(repo_root)
        vendored_out.write_text(
            json.dumps(vendored_doc, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
        )
        print(
            f"Wrote {vendored_doc['totalCartridges']} vendored cartridges across "
            f"{vendored_doc['vmCount']} VMs ({vendored_doc['sourceCount']} sources)"
        )
        return 0

    source_commit = resolve_source_commit(repo_root)

    if args.provenance_json:
        prov = build_catalog_provenance(
            dt_repo_url=args.dt_repo_url,
            repo_root=repo_root,
            source_commit=source_commit,
        )
        print(json.dumps(prov, ensure_ascii=False, indent=2))
        return 0
    rows = []
    skipped = []
    manifests = list((root.parent / "id/apps").glob("*/app.toml"))
    manifests.append(root.parent / "id/examples/tutorials/notes-wall/app.toml")
    for path in sorted(manifests, key=lambda p: p.parent.name):
        manifest = tomllib.loads(path.read_text())
        app = manifest["app"]
        key = app["id"]
        if key != path.parent.name or not re.fullmatch(r"[a-z0-9-]+", key):
            raise ValueError(f"unexpected app ID in {path}")
        if any(row["id"] == key for row in rows):
            raise ValueError(f"duplicate app ID {key}")
        service = manifest["program"]["kind"] == "local-service"
        if not service and "web" not in manifest.get("interfaces", {}):
            # ID apps without a web interface remain valid world/program apps,
            # but are not browser catalogue entries or Launchpad assets.
            continue
        target = (
            root / "services" / key / "index.html"
            if service
            else path.parent / "web/build.sh"
        )
        if not target.is_file():
            p = manifest.get("platforms", {})
            if (
                service
                or "web" in manifest.get("interfaces", {})
                or "roc-web-wasm" in p.get("supported", [])
            ):
                raise ValueError(
                    f"missing browser target for {key}: it declares a browser route or roc-web-wasm, "
                    f"so add {target.relative_to(root.parent)} or drop that declaration"
                )
            # A Roc world app with no web adapter and no browser route has no
            # page to list; it still ships on its own surfaces.
            skipped.append(key)
            continue
        p = manifest.get("platforms", {})
        provenance = resolve_license_and_provenance(
            manifest, path.parent, repo_root, source_commit
        )
        rows.append(
            dict(
                id=key,
                title=app["name"],
                version=app["version"],
                description=app["description"],
                service=service,
                permissions=p.get("permissions", []),
                platforms=["Web", *p.get("supported", [])],
                surface=p.get("default_surface", "html"),
                **provenance,
            )
        )
    metadata_path = root / "src/app-metadata.json"
    if metadata_path.is_file():
        metadata = json.loads(metadata_path.read_text(encoding="utf-8"))
        icon_dir = root / "store/cabinet-icons"
        for row in rows:
            meta = metadata.get(row["id"])
            validate_catalog_metadata(row["id"], meta, icon_dir)
            for field in METADATA_FIELDS:
                if field in meta:
                    row[field] = meta[field]
    if not rows:
        raise ValueError("No packaged apps found")
    support = run_support(root.parent / "id")
    support_out = root / "src/run-support.json"
    out = root / "src/packaged.json"
    result = json.dumps(rows, ensure_ascii=False, indent=2) + "\n"
    if args.write:
        out.write_text(result)
        support_out.write_text(json.dumps(support, indent=2) + "\n")
        vendored_doc = build_vendored_cartridges_index(
            repo_root, source_commit=source_commit
        )
        vendored_out.write_text(
            json.dumps(vendored_doc, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
        )
    else:
        existing = json.loads(out.read_text(encoding="utf-8"))
        try:
            validate_packaged_source_fields(existing, require_license_url=True)
        except ValueError as exc:
            raise SystemExit(f"Invalid packaged.json source metadata: {exc}") from exc
        if normalize_for_check(existing) != normalize_for_check(rows):
            raise SystemExit("Regenerate packaged.json with python3 catalog.py --write")
        if json.loads(support_out.read_text(encoding="utf-8")) != support:
            # Every build and release runs --write first, so this copy never ships stale.
            print(
                "note: run-support.json is behind the app sources; refresh it with "
                "python3 catalog.py --write",
                file=sys.stderr,
            )
        if not vendored_out.is_file():
            raise SystemExit(
                "Regenerate vendored-cartridges.json with python3 catalog.py --write-vendored-cartridges"
            )
        existing_vendored = json.loads(vendored_out.read_text(encoding="utf-8"))
        try:
            validate_vendored_cartridges_index(
                existing_vendored, require_license_url=True
            )
        except ValueError as exc:
            raise SystemExit(f"Invalid vendored-cartridges.json: {exc}") from exc
        expected_vendored = build_vendored_cartridges_index(
            repo_root, source_commit=source_commit
        )
        if normalize_vendored_for_check(
            existing_vendored
        ) != normalize_vendored_for_check(expected_vendored):
            raise SystemExit(
                "Regenerate vendored-cartridges.json with python3 catalog.py --write-vendored-cartridges"
            )
    print(
        f"Found {len(rows)} ID apps ({sum(not r['service'] for r in rows)} Roc modules)"
    )
    if skipped:
        print(
            f"Skipped {len(skipped)} apps with no browser surface: {', '.join(skipped)}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
