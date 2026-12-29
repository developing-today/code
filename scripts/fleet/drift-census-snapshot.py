#!/usr/bin/env python3
"""Build a live Cloudflare input snapshot for the drift census (#14134 U1).

Command line: exactly `--workers-json PATH --main-rev SHA --output PATH`.
Cloudflare credentials come from `CLOUDFLARE_ACCOUNT_ID` and
`CLOUDFLARE_API_TOKEN`. Arguments and credentials are validated before
reading the inventory, making network requests, or writing the snapshot.
Unknown and duplicate options are errors.

The read-only snapshot reads each in-service Worker's active Cloudflare
deployment and version metadata. It prefers the full revision in the version
message, then resolves a repository-generated `git-<sha>` or `gha-<sha>` tag
against fetched git history. Missing, split, ambiguous, or malformed revisions
stay `unreadable`, so the census reports the gap rather than guessing or omitting
the Worker.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from urllib.parse import quote
from urllib.request import Request, urlopen

SHA_RE = re.compile(r"^[0-9a-fA-F]{40}$")

# Leaked git-redirection variables retarget `git -C <repo>` at a decoy repo
# (#24249); scrub them so the proof judges the named repository only.
GIT_REDIRECTION_VARS = (
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
)


def _scrubbed_env() -> dict:
    return {k: v for k, v in os.environ.items() if k not in GIT_REDIRECTION_VARS}


def _cloudflare_json(url: str, api_token: str) -> dict:
    request = Request(
        url,
        headers={
            "Accept": "application/json",
            "Authorization": f"Bearer {api_token}",
        },
    )
    with urlopen(request, timeout=10) as response:
        document = json.loads(response.read(256 * 1024))
    return document if isinstance(document, dict) else {}


def _git_tag_revision(tag: object) -> str | None:
    """Resolve a repository-generated git-SHA tag only when git proves it unique."""
    if not isinstance(tag, str):
        return None
    match = re.fullmatch(r"(?:git|gha)-([0-9a-fA-F]{12,40})", tag)
    if not match:
        return None
    prefix = match.group(1).lower()
    repository = Path(__file__).resolve().parents[2]
    try:
        result = subprocess.run(
            [
                "git",
                "-C",
                str(repository),
                "rev-parse",
                "--verify",
                f"{prefix}^{{commit}}",
            ],
            check=False,
            capture_output=True,
            text=True,
            timeout=10,
            env=_scrubbed_env(),
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    revision = result.stdout.strip().lower()
    if result.returncode != 0 or not SHA_RE.fullmatch(revision):
        return None
    return revision if revision.startswith(prefix) else None


def _annotation_diagnostic(result: dict) -> str:
    """Describe allow-listed annotation shapes without emitting annotation values."""
    metadata = result.get("metadata")
    candidates = [
        ("top-level", result.get("annotations")),
        (
            "metadata",
            metadata.get("annotations") if isinstance(metadata, dict) else None,
        ),
    ]
    present = [
        (source, value) for source, value in candidates if isinstance(value, dict)
    ]
    sources = "+".join(source for source, _ in present) or "none"

    message_values = [annotations.get("workers/message") for _, annotations in present]
    if any(
        isinstance(value, str)
        and re.search(r"(?<![0-9a-fA-F])[0-9a-fA-F]{40}(?![0-9a-fA-F])", value)
        for value in message_values
    ):
        message_shape = "full-sha"
    elif any(isinstance(value, str) for value in message_values):
        message_shape = "present-non-sha"
    elif any("workers/message" in annotations for _, annotations in present):
        message_shape = "non-string"
    else:
        message_shape = "absent"

    tag_values = [annotations.get("workers/tag") for _, annotations in present]
    tag_shapes: list[str] = []
    for tag in tag_values:
        if not isinstance(tag, str):
            if any("workers/tag" in annotations for _, annotations in present):
                tag_shapes.append("non-string")
            continue
        match = re.fullmatch(r"(git|gha)-([0-9a-fA-F]{12,40})", tag)
        if not match:
            tag_shapes.append(
                "malformed-known-prefix"
                if tag.startswith(("git-", "gha-"))
                else "other"
            )
            continue
        provider, prefix = match.groups()
        tag_shapes.append(f"{provider}-{len(prefix)}-hex")
    tag_shape = "+".join(dict.fromkeys(tag_shapes)) or "absent"
    return f"annotations={sources}; message={message_shape}; tag={tag_shape}"


def _active_revision_details(
    worker_name: str, account_id: str, api_token: str
) -> tuple[str, str]:
    """Read one active revision and return a redacted shape diagnostic."""
    worker = quote(worker_name, safe="")
    base = f"https://api.cloudflare.com/client/v4/accounts/{account_id}"
    deployments = _cloudflare_json(
        f"{base}/workers/scripts/{worker}/deployments?per_page=1", api_token
    )
    result = deployments.get("result")
    deployment_rows = result.get("deployments") if isinstance(result, dict) else None
    if deployments.get("success") is not True or not deployment_rows:
        return "unreadable", "active-deployment=unavailable"
    active = deployment_rows[0]
    versions = active.get("versions") if isinstance(active, dict) else None
    if not isinstance(versions, list) or not versions:
        return "unreadable", "active-versions=absent"
    if (
        len(versions) != 1
        or not isinstance(versions[0], dict)
        or versions[0].get("percentage") != 100
    ):
        return (
            "unreadable",
            f"active-versions=count-{len(versions)}-or-not-single-100-percent",
        )
    version_id = versions[0].get("version_id")
    if not isinstance(version_id, str) or not re.fullmatch(
        r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}",
        version_id,
    ):
        return "unreadable", "active-version-id=invalid"
    version = _cloudflare_json(
        f"{base}/workers/workers/{worker}/versions/{quote(version_id, safe='')}",
        api_token,
    )
    if version.get("success") is not True:
        return "unreadable", "version-metadata=unavailable"
    result = version.get("result")
    if not isinstance(result, dict):
        return "unreadable", "version-result=invalid"
    diagnostic = _annotation_diagnostic(result)
    metadata = result.get("metadata")
    annotations = [
        result.get("annotations"),
        metadata.get("annotations") if isinstance(metadata, dict) else None,
    ]
    for candidate in annotations:
        message = (
            candidate.get("workers/message") if isinstance(candidate, dict) else None
        )
        if isinstance(message, str):
            match = re.search(
                r"(?<![0-9a-fA-F])[0-9a-fA-F]{40}(?![0-9a-fA-F])", message
            )
            if match:
                return match.group(0).lower(), diagnostic
    for candidate in annotations:
        tag = candidate.get("workers/tag") if isinstance(candidate, dict) else None
        revision = _git_tag_revision(tag)
        if revision:
            return revision, diagnostic
    return "unreadable", diagnostic


def _active_revision(worker_name: str, account_id: str, api_token: str) -> str:
    """Read one 100%-active version's release SHA from Cloudflare metadata."""
    return _active_revision_details(worker_name, account_id, api_token)[0]


def observe_workers(
    workers: list[dict],
    account_id: str,
    api_token: str,
    diagnostics: dict[str, str] | None = None,
) -> dict[str, str]:
    """Return active full SHAs; unavailable in-service Workers stay visible.

    Optional diagnostics contain only allow-listed field shape classifications,
    never annotation values or arbitrary metadata keys.
    """
    observed: dict[str, str] = {}
    for worker in workers:
        if not isinstance(worker, dict) or worker.get("state") != "in service":
            continue
        name = worker.get("name")
        if not isinstance(name, str) or not name:
            raise ValueError("in-service Worker is missing its name")
        if name in observed:
            # Duplicate in-service name (#24106): plain assignment
            # silently overwrote the first probe's revision and
            # diagnostic and undercounted the snapshot. Fail closed
            # like the nameless case; main maps this to a named
            # inventory error.
            raise ValueError(f"duplicate in-service Worker name: {name!r:.80}")

        try:
            version, diagnostic = _active_revision_details(name, account_id, api_token)
        except (OSError, TimeoutError, ValueError) as exc:
            version = "unreadable"
            diagnostic = f"probe-error={type(exc).__name__}"
        observed[name] = version
        if diagnostics is not None:
            diagnostics[name] = diagnostic
    return observed


class StoreOnce(argparse.Action):
    """Store one declared option value, rejecting repeated occurrences."""

    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, self.dest, None) is not None:
            parser.error(f"{option_string or self.dest} may be specified only once")
        setattr(namespace, self.dest, values)


def parser() -> argparse.ArgumentParser:
    result = argparse.ArgumentParser(allow_abbrev=False)
    result.add_argument("--workers-json", required=True, action=StoreOnce)
    result.add_argument("--main-rev", required=True, action=StoreOnce)
    result.add_argument("--output", required=True, action=StoreOnce)
    return result


def main(argv: list[str] | None = None) -> int:
    args = parser().parse_args(argv)
    if not SHA_RE.fullmatch(args.main_rev):
        parser().error("--main-rev must be a full 40-character commit SHA")
    account_id = os.environ.get("CLOUDFLARE_ACCOUNT_ID", "")
    api_token = os.environ.get("CLOUDFLARE_API_TOKEN", "")
    if not re.fullmatch(r"[0-9a-fA-F]{32}", account_id) or not api_token:
        parser().error("CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN are required")

    try:
        inventory = json.loads(Path(args.workers_json).read_text())
    except (OSError, json.JSONDecodeError) as exc:
        print(f"cannot read Worker inventory: {exc}", file=sys.stderr)
        return 1
    if not isinstance(inventory, dict) or not isinstance(
        inventory.get("workers"), list
    ):
        print("Worker inventory must contain a workers array", file=sys.stderr)
        return 1

    diagnostics: dict[str, str] = {}
    try:
        workers = observe_workers(
            inventory["workers"], account_id, api_token, diagnostics=diagnostics
        )
    except ValueError as exc:
        # A nameless in-service Worker is an inventory shape error
        # (#23977): fail closed named, never a traceback.
        print(f"invalid Worker inventory: {exc}", file=sys.stderr)
        return 1
    if not workers:
        print("Worker inventory has no in-service Cloudflare Workers", file=sys.stderr)
        return 1
    fixture = {"cloudflare": {"main_rev": args.main_rev.lower(), "workers": workers}}
    try:
        Path(args.output).write_text(
            json.dumps(fixture, indent=2, sort_keys=True) + "\n"
        )
    except OSError as exc:
        # Directory / missing-parent / unwritable output (#23977):
        # named error, clean exit, no snapshot claim.
        print(f"cannot write snapshot output: {exc}", file=sys.stderr)
        return 1
    readable = sum(value != "unreadable" for value in workers.values())
    print(
        f"snapshot: {readable}/{len(workers)} in-service Workers have a live revision"
    )
    for name, revision in sorted(workers.items()):
        if revision == "unreadable":
            print(f"unreadable metadata: {name}: {diagnostics[name]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
