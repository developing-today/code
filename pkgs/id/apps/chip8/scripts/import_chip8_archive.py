#!/usr/bin/env python3
"""Bounded CC0 CHIP-8 cartridge importer, manifest generator, and verifier (#31678).

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False`` and upfront ``type=`` validators
before any subprocess, network fetch, or file write. Cross-field invariants are
checked via ``parser.error()``. Exit codes:
  0 - pass
  1 - validation failure (fail-closed)
  2 - usage, symlink/IO, or network error
"""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys
import urllib.error
import urllib.parse
import urllib.request

PINNED_REPO = "https://github.com/JohnEarnest/chip8Archive"
PINNED_REVISION = "761e3ffc63f43e6a849e80714122feff2afca208"
PINNED_TREE_URL = f"{PINNED_REPO}/tree/{PINNED_REVISION}"
PINNED_LICENSE_URL = f"{PINNED_REPO}/blob/{PINNED_REVISION}/Readme.md"
VENDOR_REPO = "https://github.com/developing-today-vendored/chip8Archive"
VENDOR_REVISION = PINNED_REVISION
VENDOR_TREE_URL = f"{VENDOR_REPO}/tree/{VENDOR_REVISION}"
VENDOR_BLOB_PREFIX = f"{VENDOR_REPO}/blob/{VENDOR_REVISION}/roms/"
EXPECTED_RAW_PREFIX = (
    f"https://raw.githubusercontent.com/JohnEarnest/chip8Archive/{PINNED_REVISION}/roms/"
)
PROGRAMS_JSON_BLOB_SHA1 = "ca0fd615fb7f8616e1b7fe1299dd3c97a0c2ba08"
ARCHIVE_README_BLOB_SHA1 = "ed1ce971edce36812ea8f347471067df310d32be"

NOTICE_SCHEMA = "id.license-notice/v1"
NOTICE_SYSTEM_ID = "chip8"
NOTICE_COMPONENT = "chip8-archive-base-roms"
NOTICE_ATTRIBUTION = "JohnEarnest/chip8Archive contributors (CC0-1.0)"
NOTICE_EVIDENCE = (
    f"JohnEarnest/chip8Archive Readme.md (blob {ARCHIVE_README_BLOB_SHA1}) places all archive "
    f"contents under CC0-1.0; programs.json blob {PROGRAMS_JSON_BLOB_SHA1}. All 76 shipped "
    "CHIP-8, Super-CHIP, and XO-CHIP ROMs are verified by byte size, Git blob SHA-1, and SHA-256. "
    "chip-8/chip-8-database (MIT schemas/quirks only; no database/programs.json prose copied)."
)

M1_MANIFEST_REQUIRED_KEYS = frozenset(
    {
        "schema",
        "cartridgeId",
        "systemId",
        "profileId",
        "title",
        "creator",
        "releaseDate",
        "spdx",
        "upstreamUrl",
        "upstreamRevision",
        "sha256",
        "sizeBytes",
        "description",
        "licenseEvidence",
        "quirks",
        "keyMap",
        "deepLink",
    }
)
M1_MANIFEST_OPTIONAL_KEYS = frozenset(
    {
        "runtimeKind",
        "rocAppPlatform",
        "compatibilityScope",
        "vendorUrl",
        "vendorRevision",
        "licenseState",
        "boardId",
    }
)
M1_MANIFEST_ALLOWED_KEYS = M1_MANIFEST_REQUIRED_KEYS | M1_MANIFEST_OPTIONAL_KEYS
ALLOWED_LICENSE_STATES = frozenset({"declared", "detected", "disagreement", "unknown"})
SHIPPABLE_LICENSE_STATES = frozenset({"declared", "detected"})

MAX_BASE_CHIP8_ROM_BYTES = 3584
MAX_ROM_BYTES_BY_PROFILE = {
    "chip8": 3584,
    "superchip": 3584,
    "xochip": 65024,
}
MAX_ANY_CHIP8_ROM_BYTES = 65024
PLATFORM_TO_PROFILE = {
    "chip8": "chip8",
    "schip": "superchip",
    "xochip": "xochip",
}
VERDICT_TO_PLATFORM = {
    "ALLOW_BASE_CHIP8": "chip8",
    "ALLOW_AFTER_31680_SCHIP": "schip",
    "ALLOW_AFTER_31680_XOCHIP": "xochip",
}
APPROVED_BASE_VERDICT = "ALLOW_BASE_CHIP8"
APPROVED_VERDICTS = frozenset(VERDICT_TO_PLATFORM.keys())
APPROVED_BASE_SPDX = "CC0-1.0"
APPROVED_SPDX = frozenset(
    {"CC0-1.0", "MIT", "BSD-2-Clause", "BSD-3-Clause", "Apache-2.0", "ISC", "Unlicense"}
)
FORBIDDEN_VERDICTS = frozenset(
    {
        "HOLD_MISSING_LICENSE",
        "EXCLUDE_NC_OR_GPL",
        "EXCLUDE_TRADEMARK_CLONE",
    }
)
FORBIDDEN_LICENSE_RE = re.compile(
    r"(?<![a-z0-9])(?:(?:nc|non[-_ ]?commercial)(?![a-z0-9])|(?:agpl|lgpl|gpl)(?:v?\d|(?![a-z0-9])))",
    re.IGNORECASE,
)
SAFE_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$")
KEBAB_SLUG_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
RAW_ROM_URL_RE = re.compile(
    rf"^https://raw\.githubusercontent\.com/JohnEarnest/chip8Archive/{PINNED_REVISION}/roms/([A-Za-z0-9][A-Za-z0-9_-]{{0,63}})\.ch8$"
)
RELEASE_DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
SHA1_RE = re.compile(r"^[0-9a-f]{40}$")
BOARD_ID_RE = re.compile(r"^system:([a-z0-9-]+):cart:([a-z0-9-]+)$")
EXPECTED_COUNTS = {
    "ALLOW_BASE_CHIP8": 40,
    "ALLOW_AFTER_31680_SCHIP": 17,
    "ALLOW_AFTER_31680_XOCHIP": 19,
    "HOLD_MISSING_LICENSE": 12,
    "EXCLUDE_NC_OR_GPL": 0,
    "EXCLUDE_TRADEMARK_CLONE": 16,
}

ARCHIVE_README_EXCERPT = (
    'everything in this repository is placed under the '
    '[Creative Commons 0](https://creativecommons.org/share-your-work/public-domain/cc0/) '
    '"No Rights Reserved" license.\n\n'
    "Submitting a pull request indicates that you're willing to adhere to the licensing "
    "agreement as indicated above. _Please do not submit programs which are not yours to license!_"
)

CHIP8_DATABASE_NOTE = (
    "chip-8/chip-8-database (MIT schemas/quirks only; no database/programs.json prose descriptions copied)."
)

# Canonical CC0-1.0 Universal legal code fetched from
# https://creativecommons.org/publicdomain/zero/1.0/legalcode.txt
CC0_1_0_LEGALCODE = """Creative Commons Legal Code

CC0 1.0 Universal

    CREATIVE COMMONS CORPORATION IS NOT A LAW FIRM AND DOES NOT PROVIDE
    LEGAL SERVICES. DISTRIBUTION OF THIS DOCUMENT DOES NOT CREATE AN
    ATTORNEY-CLIENT RELATIONSHIP. CREATIVE COMMONS PROVIDES THIS
    INFORMATION ON AN "AS-IS" BASIS. CREATIVE COMMONS MAKES NO WARRANTIES
    REGARDING THE USE OF THIS DOCUMENT OR THE INFORMATION OR WORKS
    PROVIDED HEREUNDER, AND DISCLAIMS LIABILITY FOR DAMAGES RESULTING FROM
    THE USE OF THIS DOCUMENT OR THE INFORMATION OR WORKS PROVIDED
    HEREUNDER.

Statement of Purpose

The laws of most jurisdictions throughout the world automatically confer
exclusive Copyright and Related Rights (defined below) upon the creator
and subsequent owner(s) (each and all, an "owner") of an original work of
authorship and/or a database (each, a "Work").

Certain owners wish to permanently relinquish those rights to a Work for
the purpose of contributing to a commons of creative, cultural and
scientific works ("Commons") that the public can reliably and without fear
of later claims of infringement build upon, modify, incorporate in other
works, reuse and redistribute as freely as possible in any form whatsoever
and for any purposes, including without limitation commercial purposes.
These owners may contribute to the Commons to promote the ideal of a free
culture and the further production of creative, cultural and scientific
works, or to gain reputation or greater distribution for their Work in
part through the use and efforts of others.

For these and/or other purposes and motivations, and without any
expectation of additional consideration or compensation, the person
associating CC0 with a Work (the "Affirmer"), to the extent that he or she
is an owner of Copyright and Related Rights in the Work, voluntarily
elects to apply CC0 to the Work and publicly distribute the Work under its
terms, with knowledge of his or her Copyright and Related Rights in the
Work and the meaning and intended legal effect of CC0 on those rights.

1. Copyright and Related Rights. A Work made available under CC0 may be
protected by copyright and related or neighboring rights ("Copyright and
Related Rights"). Copyright and Related Rights include, but are not
limited to, the following:

  i. the right to reproduce, adapt, distribute, perform, display,
     communicate, and translate a Work;
 ii. moral rights retained by the original author(s) and/or performer(s);
iii. publicity and privacy rights pertaining to a person's image or
     likeness depicted in a Work;
 iv. rights protecting against unfair competition in regards to a Work,
     subject to the limitations in paragraph 4(a), below;
  v. rights protecting the extraction, dissemination, use and reuse of data
     in a Work;
 vi. database rights (such as those arising under Directive 96/9/EC of the
     European Parliament and of the Council of 11 March 1996 on the legal
     protection of databases, and under any national implementation
     thereof, including any amended or successor version of such
     directive); and
vii. other similar, equivalent or corresponding rights throughout the
     world based on applicable law or treaty, and any national
     implementations thereof.

2. Waiver. To the greatest extent permitted by, but not in contravention
of, applicable law, Affirmer hereby overtly, fully, permanently,
irrevocably and unconditionally waives, abandons, and surrenders all of
Affirmer's Copyright and Related Rights and associated claims and causes
of action, whether now known or unknown (including existing as well as
future claims and causes of action), in the Work (i) in all territories
worldwide, (ii) for the maximum duration provided by applicable law or
treaty (including future time extensions), (iii) in any current or future
medium and for any number of copies, and (iv) for any purpose whatsoever,
including without limitation commercial, advertising or promotional
purposes (the "Waiver"). Affirmer makes the Waiver for the benefit of each
member of the public at large and to the detriment of Affirmer's heirs and
successors, fully intending that such Waiver shall not be subject to
revocation, rescission, cancellation, termination, or any other legal or
equitable action to disrupt the quiet enjoyment of the Work by the public
as contemplated by Affirmer's express Statement of Purpose.

3. Public License Fallback. Should any part of the Waiver for any reason
be judged legally invalid or ineffective under applicable law, then the
Waiver shall be preserved to the maximum extent permitted taking into
account Affirmer's express Statement of Purpose. In addition, to the
extent the Waiver is so judged Affirmer hereby grants to each affected
person a royalty-free, non transferable, non sublicensable, non exclusive,
irrevocable and unconditional license to exercise Affirmer's Copyright and
Related Rights in the Work (i) in all territories worldwide, (ii) for the
maximum duration provided by applicable law or treaty (including future
time extensions), (iii) in any current or future medium and for any number
of copies, and (iv) for any purpose whatsoever, including without
limitation commercial, advertising or promotional purposes (the
"License"). The License shall be deemed effective as of the date CC0 was
applied by Affirmer to the Work. Should any part of the License for any
reason be judged legally invalid or ineffective under applicable law, such
partial invalidity or ineffectiveness shall not invalidate the remainder
of the License, and in such case Affirmer hereby affirms that he or she
will not (i) exercise any of his or her remaining Copyright and Related
Rights in the Work or (ii) assert any associated claims and causes of
action with respect to the Work, in either case contrary to Affirmer's
express Statement of Purpose.

4. Limitations and Disclaimers.

 a. No trademark or patent rights held by Affirmer are waived, abandoned,
    surrendered, licensed or otherwise affected by this document.
 b. Affirmer offers the Work as-is and makes no representations or
    warranties of any kind concerning the Work, express, implied,
    statutory or otherwise, including without limitation warranties of
    title, merchantability, fitness for a particular purpose, non
    infringement, or the absence of latent or other defects, accuracy, or
    the present or absence of errors, whether or not discoverable, all to
    the greatest extent permissible under applicable law.
 c. Affirmer disclaims responsibility for clearing rights of other persons
    that may apply to the Work or any use thereof, including without
    limitation any person's Copyright and Related Rights in the Work.
    Further, Affirmer disclaims responsibility for obtaining any necessary
    consents, permissions or other rights required for any use of the
    Work.
 d. Affirmer understands and acknowledges that Creative Commons is not a
    party to this document and has no duty or obligation with respect to
    this CC0 or use of the Work."""

REPO_ROOT = Path(__file__).resolve().parents[5]
DEFAULT_INVENTORY = REPO_ROOT / "pkgs/id/apps/chip8/cartridges/inventory.json"
DEFAULT_ROMS_DIR = REPO_ROOT / "pkgs/id/apps/chip8/cartridges/roms"
DEFAULT_MANIFEST = REPO_ROOT / "pkgs/id/apps/chip8/cartridges/manifest.json"
DEFAULT_NOTICE_JSON = REPO_ROOT / "pkgs/id-explorer/platforms/notices/chip8-archive.json"
DEFAULT_NOTICES_MD = REPO_ROOT / "pkgs/id/apps/chip8/cartridges/THIRD_PARTY_NOTICES.md"


def nonempty_path(raw: str) -> Path:
    if not raw or not raw.strip() or "\x00" in raw:
        raise argparse.ArgumentTypeError("path must not be empty or contain NUL bytes")
    return Path(raw)


def read_regular_bytes(path: Path) -> bytes:
    """Read a regular non-symlink file using O_NOFOLLOW and fstat verification."""
    if path.is_symlink():
        raise OSError(f"expected a regular non-symlink file: {path}")
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0)
    try:
        fd = os.open(path, flags)
    except OSError as exc:
        raise OSError(f"expected a regular non-symlink file: {path} ({exc})") from exc
    with os.fdopen(fd, "rb") as stream:
        meta = os.fstat(stream.fileno())
        if not stat.S_ISREG(meta.st_mode):
            raise OSError(f"not a regular file: {path}")
        return stream.read()


def read_regular_json(path: Path):
    raw = read_regular_bytes(path)
    try:
        return json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise ValueError(f"invalid JSON in {path}: {exc}") from exc


def write_regular_bytes(path: Path, data: bytes) -> None:
    if path.is_symlink():
        raise OSError(f"refusing to write through symlink: {path}")
    if path.parent.is_symlink():
        raise OSError(f"refusing to write into symlinked parent directory: {path.parent}")
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f".{path.name}.tmp.{os.getpid()}")
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
    try:
        if tmp.is_symlink():
            raise OSError(f"refusing to write through symlink temp file: {tmp}")
        fd = os.open(tmp, flags, 0o644)
        with os.fdopen(fd, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        if path.is_symlink():
            raise OSError(f"refusing to replace symlink: {path}")
        os.replace(tmp, path)
    finally:
        if tmp.is_symlink() or tmp.exists():
            tmp.unlink(missing_ok=True)


def git_blob_sha1(data: bytes) -> str:
    header = f"blob {len(data)}\0".encode("ascii")
    return hashlib.sha1(header + data).hexdigest()


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def is_safe_id(value: object) -> bool:
    if not isinstance(value, str):
        return False
    if ".." in value or "/" in value or "\\" in value or "\x00" in value:
        return False
    return bool(SAFE_ID_RE.fullmatch(value))


def to_kebab_slug(upstream_id: str) -> str:
    return upstream_id.lower().replace("_", "-")


def is_valid_release_date(value: object) -> bool:
    if not isinstance(value, str) or not RELEASE_DATE_RE.fullmatch(value):
        return False
    try:
        datetime.date.fromisoformat(value)
    except ValueError:
        return False
    return True


def validate_license_field(spdx: object, evidence: object, require_cc0: bool = True) -> list[str]:
    errors: list[str] = []
    if not isinstance(spdx, str) or not spdx.strip():
        errors.append("missing or empty spdx license identifier")
        return errors
    spdx_clean = spdx.strip()
    if FORBIDDEN_LICENSE_RE.search(spdx_clean):
        errors.append(f"forbidden NC/GPL license token in spdx: {spdx_clean!r}")
    if spdx_clean not in APPROVED_SPDX:
        errors.append(f"spdx {spdx_clean!r} is not in approved commercial-safe permissive list")
    if require_cc0 and spdx_clean != APPROVED_BASE_SPDX:
        errors.append(f"base chip8Archive entry must use {APPROVED_BASE_SPDX}, got {spdx_clean!r}")
    if not isinstance(evidence, str) or not evidence.strip():
        errors.append("missing or empty licenseEvidence")
    elif FORBIDDEN_LICENSE_RE.search(evidence):
        errors.append("forbidden NC/GPL token found in licenseEvidence")
    return errors


def validate_safe_rom_path(rom_path: object, entry_id: str) -> list[str]:
    errors: list[str] = []
    if not isinstance(rom_path, str) or not rom_path.strip():
        return ["missing or empty romPath"]
    expected = f"pkgs/id/apps/chip8/cartridges/roms/{entry_id}.ch8"
    if ".." in rom_path or "\\" in rom_path or rom_path.startswith("/") or "\x00" in rom_path:
        errors.append(f"unsafe romPath (path traversal or absolute): {rom_path!r}")
    elif rom_path != expected:
        errors.append(f"romPath {rom_path!r} must equal {expected!r}")
    return errors


def validate_inventory(inventory: object) -> list[str]:
    errors: list[str] = []
    if not isinstance(inventory, dict):
        return ["inventory root must be a JSON object"]
    if inventory.get("schema") != "id.chip8-archive-inventory/v1":
        errors.append(f"unexpected inventory schema: {inventory.get('schema')!r}")
    if inventory.get("upstreamRevision") != PINNED_REVISION:
        errors.append(f"inventory upstreamRevision must be pinned to {PINNED_REVISION}")
    if inventory.get("programsJsonBlobSha1") != PROGRAMS_JSON_BLOB_SHA1:
        errors.append("inventory programsJsonBlobSha1 mismatch")
    if inventory.get("spdx") != APPROVED_BASE_SPDX:
        errors.append(f"inventory spdx must be {APPROVED_BASE_SPDX}")
    policy = inventory.get("policy")
    if not isinstance(policy, dict) or policy.get("noNC") is not True or policy.get("noGPL") is not True:
        errors.append("inventory policy must explicitly confirm noNC: true and noGPL: true")
    entries = inventory.get("entries")
    if not isinstance(entries, list) or len(entries) != 104:
        errors.append(f"inventory entries must contain exactly 104 items, got {len(entries) if isinstance(entries, list) else type(entries).__name__}")
        return errors

    seen_ids: set[str] = set()
    counts: dict[str, int] = {k: 0 for k in EXPECTED_COUNTS}
    for idx, entry in enumerate(entries):
        if not isinstance(entry, dict):
            errors.append(f"inventory entry[{idx}] is not an object")
            continue
        eid = entry.get("id")
        if not is_safe_id(eid):
            errors.append(f"inventory entry[{idx}] has invalid/unsafe id: {eid!r}")
            continue
        if eid in seen_ids:
            errors.append(f"duplicate inventory id: {eid!r}")
        seen_ids.add(eid)
        if entry.get("cartridgeId") != f"chip8/{eid}":
            errors.append(f"{eid}: cartridgeId mismatch")
        if entry.get("upstreamRevision") != PINNED_REVISION:
            errors.append(f"{eid}: upstreamRevision not pinned")
        expected_url = f"https://raw.githubusercontent.com/JohnEarnest/chip8Archive/{PINNED_REVISION}/roms/{eid}.ch8"
        if entry.get("upstreamUrl") != expected_url:
            errors.append(f"{eid}: upstreamUrl does not match pinned raw URL")
        blob = entry.get("gitBlobSha1")
        if not isinstance(blob, str) or not SHA1_RE.fullmatch(blob):
            errors.append(f"{eid}: invalid gitBlobSha1")
        size = entry.get("sizeBytes")
        if not isinstance(size, int) or isinstance(size, bool) or size <= 0:
            errors.append(f"{eid}: sizeBytes must be a positive integer")
        verdict = entry.get("verdict")
        if verdict not in counts:
            errors.append(f"{eid}: unknown verdict {verdict!r}")
            continue
        counts[verdict] += 1
        errors.extend(f"{eid}: {msg}" for msg in validate_license_field(entry.get("spdx"), entry.get("licenseEvidence")))
        if verdict in APPROVED_VERDICTS:
            expected_plat = VERDICT_TO_PLATFORM[verdict]
            if entry.get("platform") != expected_plat:
                errors.append(
                    f"{eid}: {verdict} entry must have platform {expected_plat!r}, got {entry.get('platform')!r}"
                )
            profile = PLATFORM_TO_PROFILE.get(expected_plat, "chip8")
            max_bytes = MAX_ROM_BYTES_BY_PROFILE[profile]
            if isinstance(size, int) and size > max_bytes:
                errors.append(f"{eid}: {profile} ROM exceeds {max_bytes} bytes ({size})")
            rate = entry.get("tickrate")
            if rate is not None and (type(rate) is not int or not 1 <= rate <= 10000):
                errors.append(f"{eid}: invalid archive tickrate")
            desc = entry.get("description")
            if not isinstance(desc, str) or not desc.strip():
                errors.append(f"{eid}: {verdict} entry must have non-empty original description")
    if counts != EXPECTED_COUNTS:
        errors.append(f"inventory verdict counts mismatch: expected {EXPECTED_COUNTS}, got {counts}")
    if inventory.get("counts") != counts:
        errors.append(f"inventory declared counts mismatch: {inventory.get('counts')} != {counts}")
    if inventory.get("totalEntries") != len(entries):
        errors.append("inventory totalEntries does not match len(entries)")
    return errors


def extract_upstream_id(upstream_url: object) -> str | None:
    if not isinstance(upstream_url, str):
        return None
    match = RAW_ROM_URL_RE.fullmatch(upstream_url)
    if not match:
        return None
    eid = match.group(1)
    return eid if is_safe_id(eid) else None


def validate_manifest_entry(
    entry: object,
    rom_bytes: bytes,
    inventory_by_id: dict[str, dict] | None = None,
) -> list[str]:
    """Validate one cartridge entry strictly against M1 id.cartridge-manifest/v1."""
    errors: list[str] = []
    if not isinstance(entry, dict):
        return ["manifest entry must be a JSON object"]

    if "verdict" in entry and entry.get("verdict") not in APPROVED_VERDICTS:
        errors.append(
            f"verdict {entry.get('verdict')!r} is forbidden in manifest.json (must be one of {sorted(APPROVED_VERDICTS)})"
        )

    missing_keys = sorted(M1_MANIFEST_REQUIRED_KEYS - set(entry.keys()))
    extra_keys = sorted(set(entry.keys()) - M1_MANIFEST_ALLOWED_KEYS)
    if missing_keys:
        errors.append(f"missing required id.cartridge-manifest/v1 keys: {missing_keys}")
    if extra_keys:
        errors.append(f"unexpected extra keys (additionalProperties=false): {extra_keys}")

    profile_id = entry.get("profileId")
    system_id = entry.get("systemId")
    if profile_id not in MAX_ROM_BYTES_BY_PROFILE:
        errors.append(
            f"profileId must be one of {sorted(MAX_ROM_BYTES_BY_PROFILE)}, got {profile_id!r}"
        )
    if system_id != profile_id:
        errors.append(
            f"systemId must match profileId ({profile_id!r}), got {system_id!r}"
        )
    effective_sys = system_id if isinstance(system_id, str) and system_id in MAX_ROM_BYTES_BY_PROFILE else "chip8"

    control_char_re = re.compile(r"[\x00-\x1f\x7f]")
    upstream_url = entry.get("upstreamUrl")
    if isinstance(upstream_url, str) and control_char_re.search(upstream_url):
        errors.append("upstreamUrl must not contain control characters")
    eid = extract_upstream_id(upstream_url)
    if eid is None:
        errors.append(
            f"upstreamUrl must match pinned raw roms URL {EXPECTED_RAW_PREFIX}<id>.ch8: {upstream_url!r}"
        )
        label = str(entry.get("cartridgeId", "<unknown>"))
    else:
        label = eid
        expected_slug = to_kebab_slug(eid)
        if not KEBAB_SLUG_RE.fullmatch(expected_slug):
            errors.append(f"{label}: derived kebab-case slug is invalid: {expected_slug!r}")
        if entry.get("cartridgeId") != f"{effective_sys}/{expected_slug}":
            errors.append(
                f"{label}: cartridgeId must equal '{effective_sys}/{expected_slug}', got {entry.get('cartridgeId')!r}"
            )

    if entry.get("schema") != "id.cartridge-manifest/v1":
        errors.append(f"{label}: schema must be 'id.cartridge-manifest/v1'")
    upstream_rev = entry.get("upstreamRevision")
    if isinstance(upstream_rev, str) and control_char_re.search(upstream_rev):
        errors.append(f"{label}: upstreamRevision must not contain control characters")
    if upstream_rev != PINNED_REVISION:
        errors.append(f"{label}: upstreamRevision must equal pinned commit {PINNED_REVISION}")
    if not is_valid_release_date(entry.get("releaseDate")):
        errors.append(
            f"{label}: releaseDate must be a valid YYYY-MM-DD date, got {entry.get('releaseDate')!r}"
        )

    if "vendorRevision" in entry:
        vrev = entry.get("vendorRevision")
        if isinstance(vrev, str) and control_char_re.search(vrev):
            errors.append(f"{label}: vendorRevision must not contain control characters")
        if not isinstance(vrev, str) or not SHA1_RE.fullmatch(vrev):
            errors.append(f"{label}: vendorRevision must be a 40-char lowercase hex commit SHA")
    if "vendorUrl" in entry:
        vurl = entry.get("vendorUrl")
        vrev = entry.get("vendorRevision")
        if not isinstance(vrev, str) or not SHA1_RE.fullmatch(vrev):
            errors.append(f"{label}: vendorUrl requires a matching 40-char lowercase hex vendorRevision")
        if not isinstance(vurl, str) or not vurl.startswith(("https://", "http://")):
            errors.append(f"{label}: vendorUrl must be an http/https URL")
        elif control_char_re.search(vurl):
            errors.append(f"{label}: vendorUrl must not contain control characters")
        else:
            parsed_vurl = urllib.parse.urlparse(vurl)
            vhost = (parsed_vurl.hostname or "").lower()
            has_unsafe_seg = False
            for seg in parsed_vurl.path.split("/"):
                decoded = urllib.parse.unquote(seg)
                decoded_twice = urllib.parse.unquote(decoded)
                for candidate in (seg, decoded, decoded_twice):
                    if (
                        candidate in (".", "..")
                        or "/" in candidate
                        or "\\" in candidate
                        or any(ord(c) < 0x20 or ord(c) == 0x7F for c in candidate)
                    ):
                        has_unsafe_seg = True
                        break
                if has_unsafe_seg:
                    break
            if parsed_vurl.username is not None or parsed_vurl.password is not None or "@" in parsed_vurl.netloc:
                errors.append(f"{label}: vendorUrl must not contain userinfo")
            elif not vhost or vhost.endswith("."):
                errors.append(f"{label}: vendorUrl hostname must not end with a trailing dot")
            elif has_unsafe_seg:
                errors.append(f"{label}: vendorUrl must not contain dot or encoded separator path segments")
            elif "/refs/heads/" in parsed_vurl.path or "/refs/tags/" in parsed_vurl.path:
                errors.append(f"{label}: vendorUrl must be pinned to a 40-char lowercase hex commit SHA")
            elif vhost in ("github.com", "www.github.com"):
                m = re.fullmatch(r"/[^/]+/[^/]+/(?:tree|blob|commit)/([0-9a-f]{40})(?:/.*)?", parsed_vurl.path)
                if not m:
                    errors.append(f"{label}: vendorUrl must be pinned to a 40-char lowercase hex commit SHA")
                elif isinstance(vrev, str) and SHA1_RE.fullmatch(vrev) and m.group(1) != vrev:
                    errors.append(f"{label}: vendorUrl commit SHA does not match vendorRevision {vrev}")
            elif vhost == "raw.githubusercontent.com":
                m = re.fullmatch(r"/[^/]+/[^/]+/([0-9a-f]{40})/.+", parsed_vurl.path)
                if not m:
                    errors.append(f"{label}: vendorUrl raw GitHub URL must be pinned to a 40-char lowercase hex commit SHA")
                elif isinstance(vrev, str) and SHA1_RE.fullmatch(vrev) and m.group(1) != vrev:
                    errors.append(f"{label}: vendorUrl commit SHA does not match vendorRevision {vrev}")
            else:
                m = re.search(r"/([0-9a-f]{40})(?:/|$)", parsed_vurl.path)
                if not m:
                    errors.append(f"{label}: vendorUrl must be pinned to a 40-char lowercase hex commit SHA")
                elif isinstance(vrev, str) and SHA1_RE.fullmatch(vrev) and m.group(1) != vrev:
                    errors.append(f"{label}: vendorUrl commit SHA does not match vendorRevision {vrev}")
    if "licenseState" in entry and entry.get("licenseState") not in SHIPPABLE_LICENSE_STATES:
        errors.append(
            f"{label}: licenseState must be shippable ({sorted(SHIPPABLE_LICENSE_STATES)}), got {entry.get('licenseState')!r}"
        )

    errors.extend(
        f"{label}: {msg}"
        for msg in validate_license_field(entry.get("spdx"), entry.get("licenseEvidence"))
    )

    for field in ("title", "creator", "description"):
        val = entry.get(field)
        if not isinstance(val, str) or not val.strip():
            errors.append(f"{label}: missing or empty {field}")

    quirks = entry.get("quirks")
    if not isinstance(quirks, dict):
        errors.append(f"{label}: quirks must be a JSON object")
    key_map = entry.get("keyMap")
    if not isinstance(key_map, dict) or not all(
        isinstance(k, str) and isinstance(v, str) for k, v in key_map.items()
    ):
        errors.append(f"{label}: keyMap must be a JSON object mapping strings to strings")

    max_rom_bytes = MAX_ROM_BYTES_BY_PROFILE.get(effective_sys, MAX_BASE_CHIP8_ROM_BYTES)
    if len(rom_bytes) == 0:
        errors.append(f"{label}: ROM binary is empty (0 bytes)")
    if len(rom_bytes) > max_rom_bytes:
        errors.append(
            f"{label}: ROM exceeds max {effective_sys} size ({len(rom_bytes)} > {max_rom_bytes})"
        )
    declared_size = entry.get("sizeBytes")
    if (
        not isinstance(declared_size, int)
        or isinstance(declared_size, bool)
        or declared_size != len(rom_bytes)
    ):
        errors.append(
            f"{label}: sizeBytes mismatch (declared {declared_size!r}, actual {len(rom_bytes)})"
        )

    actual_sha256 = sha256_hex(rom_bytes)
    declared_sha256 = entry.get("sha256")
    if not isinstance(declared_sha256, str) or not SHA256_RE.fullmatch(declared_sha256):
        errors.append(f"{label}: invalid sha256 format: {declared_sha256!r}")
    elif declared_sha256 != actual_sha256:
        errors.append(
            f"{label}: sha256 digest mismatch (declared {declared_sha256}, actual {actual_sha256})"
        )

    if eid is not None:
        expected_link = f"/try/system/{effective_sys}/cart/{to_kebab_slug(eid)}/?sha256={actual_sha256[:12]}"
        if entry.get("deepLink") != expected_link:
            errors.append(
                f"{label}: deepLink mismatch (expected {expected_link!r}, got {entry.get('deepLink')!r})"
            )

    if "boardId" in entry:
        board_id = entry.get("boardId")
        bm = BOARD_ID_RE.fullmatch(board_id) if isinstance(board_id, str) and len(board_id) <= 64 else None
        if not bm:
            errors.append(
                f"{label}: boardId must match 'system:<systemId|profileId>:cart:<slug>' (<= 64 chars), got {board_id!r}"
            )
        else:
            b_sys, b_slug = bm.group(1), bm.group(2)
            if b_sys not in (profile_id, system_id):
                errors.append(
                    f"{label}: boardId system {b_sys!r} must match profileId {profile_id!r} or systemId {system_id!r}"
                )
            if eid is not None and b_slug != to_kebab_slug(eid):
                errors.append(
                    f"{label}: boardId slug {b_slug!r} must match {to_kebab_slug(eid)!r}"
                )

    if inventory_by_id is not None and eid is not None:
        inv = inventory_by_id.get(eid)
        if inv is None:
            errors.append(f"{eid}: not present in inventory.json")
        else:
            actual_blob = git_blob_sha1(rom_bytes)
            if inv.get("verdict") not in APPROVED_VERDICTS:
                errors.append(
                    f"{eid}: inventory verdict is {inv.get('verdict')!r}, not in {sorted(APPROVED_VERDICTS)}"
                )
            expected_prof = PLATFORM_TO_PROFILE.get(inv.get("platform", ""))
            if expected_prof != entry.get("profileId"):
                errors.append(
                    f"{eid}: inventory platform mismatch ({inv.get('platform')!r} -> {expected_prof!r} != {entry.get('profileId')!r})"
                )
            if inv.get("gitBlobSha1") != actual_blob:
                errors.append(
                    f"{eid}: ROM gitBlobSha1 mismatch against inventory.json ({actual_blob} != {inv.get('gitBlobSha1')})"
                )
            if inv.get("sizeBytes") != declared_size:
                errors.append(f"{eid}: manifest sizeBytes differs from inventory.json")
            if inv.get("upstreamUrl") != upstream_url:
                errors.append(f"{eid}: manifest upstreamUrl differs from inventory.json")
            if inv.get("releaseDate") != entry.get("releaseDate"):
                errors.append(f"{eid}: manifest releaseDate differs from inventory.json")
    return errors


def fetch_url(url: str, max_bytes: int = MAX_ANY_CHIP8_ROM_BYTES) -> bytes:
    if not url.startswith(EXPECTED_RAW_PREFIX):
        raise ValueError(f"refusing to fetch URL outside pinned roms prefix: {url!r}")
    req = urllib.request.Request(
        url, headers={"User-Agent": "developing-today-chip8-importer/1.0"}
    )
    with urllib.request.urlopen(req, timeout=30) as resp:
        if resp.status != 200:
            raise OSError(f"HTTP {resp.status} fetching {url}")
        data = resp.read(max_bytes + 1)
        if len(data) > max_bytes:
            raise OSError(
                f"remote ROM exceeded {max_bytes} bytes before buffering: {url}"
            )
        return data


def cmd_fetch_base(inventory_path: Path, roms_dir: Path, emit_json: bool) -> int:
    if roms_dir.is_symlink():
        print(f"error: refusing to use symlinked roms directory: {roms_dir}", file=sys.stderr)
        return 2
    try:
        inventory = read_regular_json(inventory_path)
    except (OSError, ValueError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    inv_errors = validate_inventory(inventory)
    if inv_errors:
        return emit_result(False, inv_errors, {"mode": "fetch-base"}, emit_json, code=1)

    approved = [e for e in inventory["entries"] if e["verdict"] in APPROVED_VERDICTS]
    roms_dir.mkdir(parents=True, exist_ok=True)
    fetched = 0
    reused = 0
    total_bytes = 0
    for entry in approved:
        eid = entry["id"]
        profile = PLATFORM_TO_PROFILE[entry["platform"]]
        max_bytes = MAX_ROM_BYTES_BY_PROFILE[profile]
        dest = roms_dir / f"{eid}.ch8"
        if dest.is_symlink():
            print(f"error: refusing to touch symlink ROM path: {dest}", file=sys.stderr)
            return 2
        if dest.exists():
            try:
                existing = read_regular_bytes(dest)
            except OSError as exc:
                print(f"error: {exc}", file=sys.stderr)
                return 2
            if len(existing) == entry["sizeBytes"] and git_blob_sha1(existing) == entry["gitBlobSha1"]:
                reused += 1
                total_bytes += len(existing)
                continue
        url = entry["upstreamUrl"]
        try:
            data = fetch_url(url, max_bytes=max_bytes)
        except (OSError, ValueError, urllib.error.URLError) as exc:
            print(f"error: failed to fetch {eid} from {url}: {exc}", file=sys.stderr)
            return 2
        if len(data) == 0 or len(data) > max_bytes:
            return emit_result(
                False,
                [f"{eid}: fetched ROM size {len(data)} outside 1..{max_bytes}"],
                {"mode": "fetch-base"},
                emit_json,
                code=1,
            )
        if len(data) != entry["sizeBytes"]:
            return emit_result(
                False,
                [f"{eid}: fetched size {len(data)} != expected {entry['sizeBytes']}"],
                {"mode": "fetch-base"},
                emit_json,
                code=1,
            )
        actual_blob = git_blob_sha1(data)
        if actual_blob != entry["gitBlobSha1"]:
            return emit_result(
                False,
                [f"{eid}: fetched Git blob SHA-1 {actual_blob} != expected {entry['gitBlobSha1']}"],
                {"mode": "fetch-base"},
                emit_json,
                code=1,
            )
        try:
            write_regular_bytes(dest, data)
        except OSError as exc:
            print(f"error: {exc}", file=sys.stderr)
            return 2
        fetched += 1
        total_bytes += len(data)

    return emit_result(
        True,
        [],
        {
            "mode": "fetch-base",
            "approvedCount": len(approved),
            "fetched": fetched,
            "reused": reused,
            "totalBytes": total_bytes,
            "upstreamRevision": PINNED_REVISION,
        },
        emit_json,
        code=0,
    )


def render_notices_markdown(cartridges: list[dict], cc0_text: str) -> str:
    lines = [
        "# CHIP-8 Cartridge Library — Third-Party Notices",
        "",
        "## Source Archive & License Grant",
        "",
        f"- **Archive**: `{PINNED_REPO}`",
        f"- **Pinned Commit**: `{PINNED_REVISION}`",
        f"- **Vendor Mirror**: `{VENDOR_TREE_URL}`",
        f"- **Vendor Revision**: `{VENDOR_REVISION}`",
        f"- **`programs.json` Blob SHA-1**: `{PROGRAMS_JSON_BLOB_SHA1}`",
        f"- **`Readme.md` Blob SHA-1**: `{ARCHIVE_README_BLOB_SHA1}`",
        "- **License**: `CC0-1.0` (Creative Commons Zero v1.0 Universal)",
        "- **Policy**: Strictly no NonCommercial (NC) and no GPL-family (GPL/AGPL/LGPL) content.",
        f"- **Companion Metadata Note**: {CHIP8_DATABASE_NOTE}",
        "",
        "### Verbatim `Readme.md` Licensing Grant",
        "",
    ]
    for qline in ARCHIVE_README_EXCERPT.splitlines():
        lines.append(f"> {qline}" if qline else ">")
    lines.extend(
        [
            "",
            f"## Shipped CHIP-8 / Super-CHIP / XO-CHIP ROMs ({len(cartridges)} Verified Entries)",
            "",
            "| Cartridge ID | Title | Creator | Release | License | Bytes | SHA-256 | Upstream URL |",
            "|---|---|---|---|---|---:|---|---|",
        ]
    )
    for c in cartridges:
        lines.append(
            f"| `{c['cartridgeId']}` | {c['title']} | {c['creator']} | "
            f"{c['releaseDate'] or '—'} | `{c['spdx']}` | {c['sizeBytes']} | "
            f"`{c['sha256']}` | {c['upstreamUrl']} |"
        )
    lines.extend(
        [
            "",
            "## CC0 1.0 Universal Legal Code",
            "",
            "```text",
            cc0_text.rstrip("\n"),
            "```",
            "",
        ]
    )
    return "\n".join(lines)


def parse_notices_table_rows(notices_md: str) -> tuple[dict[str, str], list[str]]:
    """Parse shipped ROM table rows so cartridgeId and sha256 are bound per row."""
    row_hashes: dict[str, str] = {}
    errors: list[str] = []
    row_re = re.compile(
        r"^\|\s*`([^`]+)`\s*\|[^|]*\|[^|]*\|[^|]*\|[^|]*\|\s*\d+\s*\|\s*`([0-9a-f]{64})`\s*\|[^|]*\|\s*$"
    )
    for line_no, line in enumerate(notices_md.splitlines(), start=1):
        if not line.startswith("| `"):
            continue
        match = row_re.fullmatch(line)
        if not match:
            errors.append(f"THIRD_PARTY_NOTICES.md line {line_no}: malformed ROM table row")
            continue
        cid, digest = match.group(1), match.group(2)
        if cid in row_hashes:
            errors.append(f"THIRD_PARTY_NOTICES.md duplicate table row for {cid}")
            continue
        row_hashes[cid] = digest
    return row_hashes, errors


def build_artifacts(
    inventory: dict,
    roms_dir: Path,
    cc0_text: str,
    existing_cartridges: dict[str, dict] | None = None,
) -> tuple[dict, dict, str, list[str]]:
    errors = validate_inventory(inventory)
    if errors:
        return {}, {}, "", errors

    approved = sorted(
        (e for e in inventory["entries"] if e["verdict"] in APPROVED_VERDICTS),
        key=lambda e: (PLATFORM_TO_PROFILE[e["platform"]], to_kebab_slug(e["id"])),
    )
    inv_by_id = {e["id"]: e for e in inventory["entries"]}
    cartridges: list[dict] = []
    notice_items: list[dict] = []

    for entry in approved:
        eid = entry["id"]
        slug = to_kebab_slug(eid)
        profile_id = PLATFORM_TO_PROFILE[entry["platform"]]
        system_id = profile_id
        cid = f"{system_id}/{slug}"
        rom_file = roms_dir / f"{eid}.ch8"
        try:
            data = read_regular_bytes(rom_file)
        except OSError as exc:
            errors.append(f"{eid}: cannot read ROM file: {exc}")
            continue
        digest = sha256_hex(data)
        vendor_url = f"{VENDOR_BLOB_PREFIX}{eid}.ch8"
        prev = existing_cartridges.get(cid, {}) if isinstance(existing_cartridges, dict) else {}
        quirks = prev["quirks"] if isinstance(prev.get("quirks"), dict) else entry.get("quirks", {})
        key_map = prev["keyMap"] if isinstance(prev.get("keyMap"), dict) else entry.get("keyMap", {})
        board_id = (
            prev["boardId"]
            if isinstance(prev.get("boardId"), str)
            else f"system:{profile_id}:cart:{slug}"
        )
        record = {
            "schema": "id.cartridge-manifest/v1",
            "cartridgeId": cid,
            "systemId": system_id,
            "profileId": profile_id,
            "title": entry["title"],
            "creator": entry["creator"],
            "releaseDate": entry["releaseDate"],
            "spdx": entry["spdx"],
            "licenseState": "declared",
            "upstreamUrl": entry["upstreamUrl"],
            "upstreamRevision": entry["upstreamRevision"],
            "vendorUrl": vendor_url,
            "vendorRevision": VENDOR_REVISION,
            "sha256": digest,
            "sizeBytes": len(data),
            "description": entry["description"],
            "licenseEvidence": entry["licenseEvidence"],
            "quirks": quirks,
            "keyMap": key_map,
            "deepLink": f"/try/system/{system_id}/cart/{slug}/?sha256={digest[:12]}",
            "boardId": board_id,
        }
        entry_errors = validate_manifest_entry(record, data, inv_by_id)
        if entry_errors:
            errors.extend(entry_errors)
            continue
        cartridges.append(record)
        notice_items.append(
            {
                "cartridgeId": record["cartridgeId"],
                "systemId": record["systemId"],
                "profileId": record["profileId"],
                "title": record["title"],
                "creator": record["creator"],
                "spdx": record["spdx"],
                "licenseState": record["licenseState"],
                "sha256": record["sha256"],
                "sizeBytes": record["sizeBytes"],
                "upstreamUrl": record["upstreamUrl"],
                "vendorUrl": record["vendorUrl"],
                "vendorRevision": record["vendorRevision"],
                "description": record["description"],
                "keyMap": record["keyMap"],
                "quirks": record["quirks"],
                "tickrate": entry.get("tickrate"),
            }
        )

    manifest = {
        "schema": "id.cartridge-manifest/v1",
        "systemId": "chip8",
        "profileId": "chip8",
        "profiles": ["chip8", "superchip", "xochip"],
        "sourceRepo": PINNED_REPO,
        "upstreamRevision": PINNED_REVISION,
        "vendorRepo": VENDOR_REPO,
        "vendorUrl": VENDOR_TREE_URL,
        "vendorRevision": VENDOR_REVISION,
        "spdx": APPROVED_BASE_SPDX,
        "licenseState": "declared",
        "policy": {
            "noNC": True,
            "noGPL": True,
            "chip8DatabaseNote": CHIP8_DATABASE_NOTE,
        },
        "totalCartridges": len(cartridges),
        "totalBytes": sum(c["sizeBytes"] for c in cartridges),
        "cartridges": cartridges,
    }
    notice_json = {
        "schema": NOTICE_SCHEMA,
        "systemId": NOTICE_SYSTEM_ID,
        "component": NOTICE_COMPONENT,
        "spdx": APPROVED_BASE_SPDX,
        "licenseState": "declared",
        "upstreamUrl": PINNED_TREE_URL,
        "revision": PINNED_REVISION,
        "vendorUrl": VENDOR_TREE_URL,
        "vendorRevision": VENDOR_REVISION,
        "attribution": NOTICE_ATTRIBUTION,
        "evidence": NOTICE_EVIDENCE,
        "commercialUse": True,
        "copyleftFamily": "none",
        "licenseText": cc0_text.strip(),
        "id": "chip8-archive",
        "title": "CHIP-8 Community Archive (CHIP-8, Super-CHIP & XO-CHIP)",
        "archiveUrl": PINNED_REPO,
        "upstreamRevision": PINNED_REVISION,
        "programsJsonBlobSha1": PROGRAMS_JSON_BLOB_SHA1,
        "archiveReadmeBlobSha1": ARCHIVE_README_BLOB_SHA1,
        "noNC": True,
        "noGPL": True,
        "chip8DatabaseNote": CHIP8_DATABASE_NOTE,
        "totalCartridges": len(notice_items),
        "cartridges": notice_items,
        "licenseUrl": PINNED_LICENSE_URL,
    }
    notices_md = render_notices_markdown(cartridges, cc0_text)
    return manifest, notice_json, notices_md, errors


def cmd_generate(
    inventory_path: Path,
    roms_dir: Path,
    manifest_path: Path,
    notice_json_path: Path,
    notices_md_path: Path,
    cc0_path: Path | None,
    emit_json: bool,
) -> int:
    if roms_dir.is_symlink():
        print(f"error: refusing to use symlinked roms directory: {roms_dir}", file=sys.stderr)
        return 2
    try:
        inventory = read_regular_json(inventory_path)
        cc0_text = read_regular_bytes(cc0_path).decode("utf-8") if cc0_path else CC0_1_0_LEGALCODE
    except (OSError, ValueError, UnicodeDecodeError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    existing_cartridges: dict[str, dict] = {}
    seed_manifest = (
        manifest_path
        if manifest_path.is_file() and not manifest_path.is_symlink()
        else inventory_path.parent / "manifest.json"
    )
    if seed_manifest.is_file() and not seed_manifest.is_symlink():
        try:
            prior = read_regular_json(seed_manifest)
            if isinstance(prior, dict) and isinstance(prior.get("cartridges"), list):
                for item in prior["cartridges"]:
                    if isinstance(item, dict) and isinstance(item.get("cartridgeId"), str):
                        existing_cartridges[item["cartridgeId"]] = item
        except (OSError, ValueError):
            existing_cartridges = {}
    manifest, notice_json, notices_md, errors = build_artifacts(
        inventory, roms_dir, cc0_text, existing_cartridges=existing_cartridges
    )
    if errors:
        return emit_result(False, errors, {"mode": "generate"}, emit_json, code=1)
    try:
        write_regular_bytes(manifest_path, (json.dumps(manifest, indent=2) + "\n").encode("utf-8"))
        write_regular_bytes(notice_json_path, (json.dumps(notice_json, indent=2) + "\n").encode("utf-8"))
        write_regular_bytes(notices_md_path, notices_md.encode("utf-8"))
    except OSError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    return emit_result(
        True,
        [],
        {
            "mode": "generate",
            "totalCartridges": manifest["totalCartridges"],
            "totalBytes": manifest["totalBytes"],
            "manifest": str(manifest_path),
            "noticeJson": str(notice_json_path),
            "noticesMd": str(notices_md_path),
        },
        emit_json,
        code=0,
    )


def cmd_verify(
    inventory_path: Path,
    roms_dir: Path,
    manifest_path: Path,
    notice_json_path: Path,
    notices_md_path: Path,
    emit_json: bool,
) -> int:
    try:
        inventory = read_regular_json(inventory_path)
        manifest = read_regular_json(manifest_path)
        notice_json = read_regular_json(notice_json_path)
        notices_md = read_regular_bytes(notices_md_path).decode("utf-8")
    except (OSError, ValueError, UnicodeDecodeError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2

    errors = validate_inventory(inventory)
    if errors:
        return emit_result(False, errors, {"mode": "verify"}, emit_json, code=1)

    inv_by_id = {e["id"]: e for e in inventory["entries"]}
    expected_ids = {e["id"] for e in inventory["entries"] if e["verdict"] in APPROVED_VERDICTS}

    if not isinstance(manifest, dict):
        errors.append("manifest.json must be a JSON object")
        return emit_result(False, errors, {"mode": "verify"}, emit_json, code=1)
    if manifest.get("schema") != "id.cartridge-manifest/v1":
        errors.append("manifest.json schema must be 'id.cartridge-manifest/v1'")
    if manifest.get("systemId") != "chip8":
        errors.append("manifest.json systemId must be 'chip8'")
    if manifest.get("profileId") != "chip8":
        errors.append("manifest.json profileId must be 'chip8'")
    if manifest.get("spdx") != APPROVED_BASE_SPDX:
        errors.append(f"manifest.json spdx must be {APPROVED_BASE_SPDX!r}")
    if manifest.get("sourceRepo") != PINNED_REPO:
        errors.append(f"manifest.json sourceRepo must be {PINNED_REPO!r}")
    if manifest.get("upstreamRevision") != PINNED_REVISION:
        errors.append("manifest.json upstreamRevision is not pinned")
    policy = manifest.get("policy")
    if not isinstance(policy, dict) or policy.get("noNC") is not True or policy.get("noGPL") is not True:
        errors.append("manifest.json policy must be an object confirming noNC: true and noGPL: true")

    cartridges = manifest.get("cartridges")
    if not isinstance(cartridges, list):
        errors.append("manifest.json cartridges must be a list")
        return emit_result(False, errors, {"mode": "verify"}, emit_json, code=1)

    seen_ids: set[str] = set()
    seen_cids: set[str] = set()
    manifest_by_cid: dict[str, dict] = {}
    total_bytes = 0
    for c in cartridges:
        if not isinstance(c, dict):
            errors.append("manifest contains non-object entry")
            continue
        eid = extract_upstream_id(c.get("upstreamUrl"))
        cid = c.get("cartridgeId")
        if eid is not None:
            if eid in seen_ids:
                errors.append(f"duplicate manifest id: {eid!r}")
                continue
            seen_ids.add(eid)
        if isinstance(cid, str):
            if cid in seen_cids:
                errors.append(f"duplicate manifest cartridgeId: {cid!r}")
                continue
            seen_cids.add(cid)
        if eid is None:
            errors.append(f"manifest entry has invalid/unpinned upstreamUrl: {c.get('upstreamUrl')!r}")
            continue
        rom_file = roms_dir / f"{eid}.ch8"
        try:
            data = read_regular_bytes(rom_file)
        except OSError as exc:
            errors.append(f"{eid}: cannot read ROM file: {exc}")
            continue
        total_bytes += len(data)
        errors.extend(validate_manifest_entry(c, data, inv_by_id))
        if isinstance(cid, str):
            manifest_by_cid[cid] = c

    if seen_ids != expected_ids:
        missing = sorted(expected_ids - seen_ids)
        extra = sorted(seen_ids - expected_ids)
        if missing:
            errors.append(f"manifest missing approved entries: {missing}")
        if extra:
            errors.append(f"manifest contains non-approved/extra entries: {extra}")

    if manifest.get("totalCartridges") != len(cartridges):
        errors.append("manifest.json totalCartridges mismatch")
    if manifest.get("totalBytes") != total_bytes:
        errors.append("manifest.json totalBytes mismatch")

    if not roms_dir.is_dir() or roms_dir.is_symlink():
        errors.append(f"roms directory missing or symlink: {roms_dir}")
    else:
        disk_ids = set()
        for child in roms_dir.iterdir():
            if child.is_symlink():
                errors.append(f"symlink not allowed in roms dir: {child.name}")
                continue
            if child.suffix.lower() == ".ch8":
                if child.suffix != ".ch8":
                    errors.append(f"unexpected non-lowercase .ch8 extension in roms dir: {child.name}")
                disk_ids.add(child.stem)
            else:
                errors.append(f"unexpected non-.ch8 file in roms dir: {child.name}")
        orphan = sorted(disk_ids - expected_ids)
        if orphan:
            errors.append(f"unexpected orphan .ch8 files in roms dir: {orphan}")

    # Verify notice JSON fragment matches M1 id.license-notice/v1 AND CHIP-8 parity.
    if not isinstance(notice_json, dict):
        errors.append("chip8-archive.json must be a JSON object")
    else:
        expected_notice_header = {
            "schema": NOTICE_SCHEMA,
            "systemId": NOTICE_SYSTEM_ID,
            "component": NOTICE_COMPONENT,
            "spdx": APPROVED_BASE_SPDX,
            "licenseState": "declared",
            "upstreamUrl": PINNED_TREE_URL,
            "revision": PINNED_REVISION,
            "vendorUrl": VENDOR_TREE_URL,
            "vendorRevision": VENDOR_REVISION,
            "attribution": NOTICE_ATTRIBUTION,
            "evidence": NOTICE_EVIDENCE,
            "commercialUse": True,
            "copyleftFamily": "none",
            "id": "chip8-archive",
            "archiveUrl": PINNED_REPO,
            "licenseUrl": PINNED_LICENSE_URL,
            "upstreamRevision": PINNED_REVISION,
            "programsJsonBlobSha1": PROGRAMS_JSON_BLOB_SHA1,
            "archiveReadmeBlobSha1": ARCHIVE_README_BLOB_SHA1,
            "noNC": True,
            "noGPL": True,
        }
        for field, expected_val in expected_notice_header.items():
            if notice_json.get(field) != expected_val:
                errors.append(f"chip8-archive.json header field {field!r} mismatch")
        notice_license = notice_json.get("licenseText")
        if (
            not isinstance(notice_license, str)
            or "CC0 1.0 Universal" not in notice_license
            or "Creative Commons Legal Code" not in notice_license
        ):
            errors.append("chip8-archive.json licenseText missing CC0-1.0 legal code")
        if notice_json.get("totalCartridges") != len(manifest_by_cid):
            errors.append("chip8-archive.json totalCartridges mismatch")
        notice_list = notice_json.get("cartridges")
        if not isinstance(notice_list, list):
            errors.append("chip8-archive.json cartridges must be a list")
        else:
            seen_notice_cids: set[str] = set()
            for n in notice_list:
                if not isinstance(n, dict):
                    errors.append("chip8-archive.json contains non-object entry")
                    continue
                ncid = n.get("cartridgeId")
                if not isinstance(ncid, str):
                    errors.append("chip8-archive.json entry missing string cartridgeId")
                    continue
                if ncid in seen_notice_cids:
                    errors.append(f"chip8-archive.json duplicate cartridgeId: {ncid!r}")
                    continue
                seen_notice_cids.add(ncid)
                m = manifest_by_cid.get(ncid)
                if not m:
                    continue
                source = inv_by_id.get(extract_upstream_id(m.get("upstreamUrl")), {})
                rate = source.get("tickrate")
                if "tickrate" not in n or type(n["tickrate"]) is not type(rate) or n["tickrate"] != rate:
                    errors.append(f"chip8-archive.json {ncid} field mismatch: tickrate")
                for field in (
                    "title", "creator", "spdx", "sha256", "sizeBytes", "upstreamUrl",
                    "systemId", "profileId", "description", "keyMap", "quirks",
                ):
                    if n.get(field) != m.get(field):
                        errors.append(f"chip8-archive.json {ncid} field mismatch: {field}")
            if len(notice_list) != len(manifest_by_cid) or seen_notice_cids != set(
                manifest_by_cid.keys()
            ):
                errors.append("chip8-archive.json cartridges do not match manifest.json 1:1")

    # Verify THIRD_PARTY_NOTICES.md coverage with strict per-row (cartridgeId, sha256) binding.
    if "CC0 1.0 Universal" not in notices_md or "Creative Commons Legal Code" not in notices_md:
        errors.append("THIRD_PARTY_NOTICES.md missing CC0-1.0 legal code")
    if PINNED_REVISION not in notices_md:
        errors.append("THIRD_PARTY_NOTICES.md missing pinned commit revision")
    if "Submitting a pull request indicates that you're willing to adhere" not in notices_md:
        errors.append("THIRD_PARTY_NOTICES.md missing verbatim archive Readme.md license grant")
    row_hashes, row_errors = parse_notices_table_rows(notices_md)
    errors.extend(row_errors)
    for cid, m in manifest_by_cid.items():
        if cid not in row_hashes:
            errors.append(f"THIRD_PARTY_NOTICES.md missing table row for {cid}")
        elif row_hashes[cid] != m["sha256"]:
            errors.append(
                f"THIRD_PARTY_NOTICES.md sha256 mismatch on row for {cid} "
                f"(row {row_hashes[cid]} != manifest {m['sha256']})"
            )
    extra_rows = sorted(set(row_hashes.keys()) - set(manifest_by_cid.keys()))
    if extra_rows:
        errors.append(f"THIRD_PARTY_NOTICES.md contains unexpected extra rows: {extra_rows}")

    return emit_result(
        not errors,
        errors,
        {
            "mode": "verify",
            "inventoryTotal": len(inventory["entries"]),
            "approvedCartridges": len(cartridges),
            "totalBytes": total_bytes,
            "upstreamRevision": PINNED_REVISION,
        },
        emit_json,
        code=0 if not errors else 1,
    )


def cmd_validate_rom(candidate_json: Path, rom_file: Path, emit_json: bool) -> int:
    try:
        entry = read_regular_json(candidate_json)
        data = read_regular_bytes(rom_file)
    except (OSError, ValueError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    errors = validate_manifest_entry(entry, data, inventory_by_id=None)
    return emit_result(
        not errors,
        errors,
        {"mode": "validate-rom", "romBytes": len(data)},
        emit_json,
        code=0 if not errors else 1,
    )


def emit_result(ok: bool, errors: list[str], meta: dict, emit_json: bool, code: int) -> int:
    if emit_json:
        payload = {"ok": ok, "errors": errors, **meta}
        print(json.dumps(payload, sort_keys=True), file=sys.stdout if ok else sys.stderr)
    elif ok:
        details = ", ".join(f"{k}={v}" for k, v in meta.items())
        print(f"OK ({details})")
    else:
        for msg in errors:
            print(f"FAIL: {msg}", file=sys.stderr)
    return code


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--fetch-base", action="store_true", help="fetch and verify all three approved CHIP-8 archive profiles from the pinned commit")
    mode.add_argument("--generate", action="store_true", help="offline: generate manifest.json, chip8-archive.json, THIRD_PARTY_NOTICES.md")
    mode.add_argument("--verify", action="store_true", help="offline: verify inventory, ROM digests, manifest, and notices")
    mode.add_argument("--validate-rom", action="store_true", help="offline: validate one candidate manifest entry + ROM binary")

    parser.add_argument("--inventory", type=nonempty_path, default=None, help="path to inventory.json")
    parser.add_argument("--roms-dir", type=nonempty_path, default=None, help="directory containing .ch8 ROM files")
    parser.add_argument("--manifest", type=nonempty_path, default=None, help="path to manifest.json")
    parser.add_argument("--notice-json", type=nonempty_path, default=None, help="path to chip8-archive.json")
    parser.add_argument("--notices-md", type=nonempty_path, default=None, help="path to THIRD_PARTY_NOTICES.md")
    parser.add_argument("--cc0-legalcode", type=nonempty_path, default=None, help="optional CC0-1.0 legalcode.txt override for --generate")
    parser.add_argument("--candidate-json", type=nonempty_path, default=None, help="single candidate entry JSON for --validate-rom")
    parser.add_argument("--rom-file", type=nonempty_path, default=None, help="single ROM binary file for --validate-rom")
    parser.add_argument("--json", action="store_true", help="emit machine-readable JSON output")
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    mode_flags = {
        "inventory": args.inventory,
        "roms-dir": args.roms_dir,
        "manifest": args.manifest,
        "notice-json": args.notice_json,
        "notices-md": args.notices_md,
        "cc0-legalcode": args.cc0_legalcode,
        "candidate-json": args.candidate_json,
        "rom-file": args.rom_file,
    }
    if args.fetch_base:
        allowed = {"inventory", "roms-dir"}
    elif args.generate:
        allowed = {"inventory", "roms-dir", "manifest", "notice-json", "notices-md", "cc0-legalcode"}
    elif args.verify:
        allowed = {"inventory", "roms-dir", "manifest", "notice-json", "notices-md"}
    else:
        allowed = {"candidate-json", "rom-file"}

    disallowed = [f"--{name}" for name, val in mode_flags.items() if val is not None and name not in allowed]
    if disallowed:
        parser.error(f"flag(s) not valid for selected mode: {', '.join(disallowed)}")

    if args.validate_rom and (args.candidate_json is None or args.rom_file is None):
        parser.error("--validate-rom requires both --candidate-json and --rom-file")

    inventory = args.inventory if args.inventory is not None else DEFAULT_INVENTORY
    roms_dir = args.roms_dir if args.roms_dir is not None else DEFAULT_ROMS_DIR
    manifest = args.manifest if args.manifest is not None else DEFAULT_MANIFEST
    notice_json = args.notice_json if args.notice_json is not None else DEFAULT_NOTICE_JSON
    notices_md = args.notices_md if args.notices_md is not None else DEFAULT_NOTICES_MD

    if args.fetch_base:
        return cmd_fetch_base(inventory, roms_dir, args.json)
    if args.generate:
        return cmd_generate(
            inventory,
            roms_dir,
            manifest,
            notice_json,
            notices_md,
            args.cc0_legalcode,
            args.json,
        )
    if args.verify:
        return cmd_verify(
            inventory,
            roms_dir,
            manifest,
            notice_json,
            notices_md,
            args.json,
        )
    return cmd_validate_rom(args.candidate_json, args.rom_file, args.json)


if __name__ == "__main__":
    raise SystemExit(main())
